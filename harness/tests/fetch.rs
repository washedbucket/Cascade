//! Tests of page fetching: decompression, revalidation, fresh pages served from cache, one fetch per URL per run, and
//! non-text bodies never downloaded.

use cascade_cli::network::fetch::{self, Budget, FetchOptions, Fetcher, Origin};
use extras::flate::Compression;
use extras::flate::write::GzEncoder;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ARTICLE: &str = "<!doctype html><html><head><title>Cascade &amp; Ice</title><style>body{color:red}</style><script>track()</script></head><body><nav>Home</nav><p>Cascade keeps research   cheap.</p><p>It sends &lt;nothing&gt; twice &#8212; ever.</p></body></html>";

struct Server {
    port: u16,
    requests: Arc<AtomicUsize>,
    headers: Arc<Mutex<Vec<String>>>,
    sent: Arc<AtomicUsize>,
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

async fn serve() -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let headers = Arc::new(Mutex::new(Vec::new()));
    let sent = Arc::new(AtomicUsize::new(0));
    let (count, log, bytes) = (requests.clone(), headers.clone(), sent.clone());
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else { return };
            let (count, log, bytes) = (count.clone(), log.clone(), bytes.clone());
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let Ok(read) = socket.read(&mut buffer).await else { return };
                    if read == 0 {
                        return;
                    }
                    request.extend_from_slice(&buffer[..read]);
                }
                count.fetch_add(1, Ordering::SeqCst);
                let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
                log.lock().unwrap().push(text.clone());
                let path = text.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (head, body): (String, Vec<u8>) = match path.as_str() {
                    "/article" | "/article?id=7" => {
                        if text.contains("if-none-match: \"v1\"") {
                            ("HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\n".to_string(), Vec::new())
                        } else {
                            assert!(text.contains("accept-encoding:") && text.contains("gzip"));
                            ("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Encoding: gzip\r\nETag: \"v1\"\r\nCache-Control: no-cache\r\n".to_string(), gzip(ARTICLE.as_bytes()))
                        }
                    }
                    "/fresh" => (
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: max-age=600\r\n".to_string(),
                        b"fresh for ten minutes".to_vec(),
                    ),
                    "/nostore" => (
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nETag: \"n\"\r\nCache-Control: no-store\r\n"
                            .to_string(),
                        b"never cached".to_vec(),
                    ),
                    "/image" => ("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\n".to_string(), vec![0u8; 4 << 20]),
                    "/big" => ("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n".to_string(), vec![b'a'; 8 << 20]),
                    "/same" => {
                        (format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/fresh\r\n"), Vec::new())
                    }
                    "/elsewhere" => {
                        (format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/fresh\r\n"), Vec::new())
                    }
                    _ => ("HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\n".to_string(), b"missing".to_vec()),
                };
                let response =
                    [format!("{head}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes(), body]
                        .concat();
                bytes.fetch_add(response.len(), Ordering::SeqCst);
                let _ = socket.write_all(&response).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    Server { port, requests, headers, sent }
}

fn fetcher(workspace: &std::path::Path, options: FetchOptions) -> Fetcher {
    Fetcher::local(workspace, options, Arc::new(Budget::new(64, 64 << 20)))
}

#[tokio::test]
async fn compressed_pages_are_decoded_and_reduced_to_text() {
    let server = serve().await;
    let dir = extras::tmp::tempdir().unwrap();
    let page = fetcher(dir.path(), FetchOptions::default())
        .get(&format!("http://127.0.0.1:{}/article", server.port))
        .await
        .unwrap();
    assert_eq!(page.origin, Origin::Network);
    assert_eq!(
        page.text,
        "Cascade & Ice\nHome\nCascade keeps research cheap.\nIt sends <nothing> twice \u{2014} ever."
    );
    assert!((server.sent.load(Ordering::SeqCst) as u64) < ARTICLE.len() as u64 + 256);
}

#[tokio::test]
async fn unchanged_pages_are_revalidated_instead_of_downloaded_again() {
    let server = serve().await;
    let dir = extras::tmp::tempdir().unwrap();
    let url = format!("http://127.0.0.1:{}/article", server.port);
    let first = fetcher(dir.path(), FetchOptions::default()).get(&url).await.unwrap();
    let sent_after_first = server.sent.load(Ordering::SeqCst);
    let second = fetcher(dir.path(), FetchOptions::default()).get(&url).await.unwrap();
    assert_eq!(second.origin, Origin::Revalidated);
    assert_eq!(second.received_bytes, 0);
    assert_eq!(second.text, first.text);
    assert!(server.headers.lock().unwrap().last().unwrap().contains("if-none-match: \"v1\""));
    assert!(server.sent.load(Ordering::SeqCst) - sent_after_first < 128);
    let cached = std::fs::read_dir(dir.path().join(".cascade/cache/web")).unwrap().next().unwrap().unwrap().path();
    assert!(!String::from_utf8_lossy(&std::fs::read(cached).unwrap()).contains("research"));
}

#[tokio::test]
async fn fresh_pages_are_served_without_any_request() {
    let server = serve().await;
    let dir = extras::tmp::tempdir().unwrap();
    let url = format!("http://127.0.0.1:{}/fresh", server.port);
    fetcher(dir.path(), FetchOptions::default()).get(&url).await.unwrap();
    let again = fetcher(dir.path(), FetchOptions::default()).get(&url).await.unwrap();
    assert_eq!(again.origin, Origin::Fresh);
    assert_eq!(server.requests.load(Ordering::SeqCst), 1);
    let automation = fetcher(dir.path(), FetchOptions::automation(1 << 20)).get(&url).await.unwrap();
    assert_eq!(automation.origin, Origin::Network);
    assert_eq!(server.requests.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn repeated_urls_in_one_run_are_fetched_once() {
    let server = serve().await;
    let dir = extras::tmp::tempdir().unwrap();
    let options = FetchOptions { cache: false, ..FetchOptions::default() };
    let client = fetcher(dir.path(), options);
    let base = format!("http://127.0.0.1:{}/article?id=7", server.port);
    let urls = vec![base.clone(), format!("{base}&utm_source=news#section"), format!("{base}&fbclid=abc")];
    let pages = client.get_many(&urls, 3).await;
    assert!(pages.iter().all(|page| page.is_ok()));
    assert_eq!(
        server.requests.load(Ordering::SeqCst),
        1,
        "{:?}",
        pages.iter().map(|p| p.as_ref().map(|p| p.origin)).collect::<Vec<_>>()
    );
    assert_eq!(client.budget().usage().requests, 1);
}

#[tokio::test]
async fn non_text_bodies_are_never_downloaded() {
    let server = serve().await;
    let dir = extras::tmp::tempdir().unwrap();
    let client = fetcher(dir.path(), FetchOptions::default());
    let error = client.get(&format!("http://127.0.0.1:{}/image", server.port)).await.unwrap_err();
    assert!(format!("{error:#}").contains("image/png"));
    let usage = client.budget().usage();
    assert_eq!(usage.received_bytes, 0);
    assert_eq!(usage.skipped_non_text, 1);
}

#[tokio::test]
async fn bodies_stop_at_the_byte_cap() {
    let server = serve().await;
    let dir = extras::tmp::tempdir().unwrap();
    let options = FetchOptions { max_bytes: 64 * 1024, ..FetchOptions::default() };
    let client = fetcher(dir.path(), options);
    let page = client.get(&format!("http://127.0.0.1:{}/big", server.port)).await.unwrap();
    assert!(page.truncated);
    assert_eq!(page.text.len(), 64 * 1024);
    assert_eq!(client.budget().usage().received_bytes, 64 * 1024);
}

#[tokio::test]
async fn the_run_budget_is_enforced() {
    let server = serve().await;
    let dir = extras::tmp::tempdir().unwrap();
    let options = FetchOptions { cache: false, ..FetchOptions::default() };
    let client = Fetcher::local(dir.path(), options, Arc::new(Budget::new(1, 1 << 20)));
    client.get(&format!("http://127.0.0.1:{}/fresh", server.port)).await.unwrap();
    let error = client.get(&format!("http://127.0.0.1:{}/nostore", server.port)).await.unwrap_err();
    assert!(format!("{error:#}").contains("budget"));
}

#[tokio::test]
async fn redirects_stay_on_the_same_host() {
    let server = serve().await;
    let dir = extras::tmp::tempdir().unwrap();
    let client = fetcher(dir.path(), FetchOptions { cache: false, ..FetchOptions::default() });
    let page = client.get(&format!("http://127.0.0.1:{}/same", server.port)).await.unwrap();
    assert!(page.final_url.ends_with("/fresh"));
    let error = client.get(&format!("http://127.0.0.1:{}/elsewhere", server.port)).await.unwrap_err();
    assert!(format!("{error:#}").contains("changes the host"));
}

#[tokio::test]
async fn no_store_responses_are_not_cached() {
    let server = serve().await;
    let dir = extras::tmp::tempdir().unwrap();
    let url = format!("http://127.0.0.1:{}/nostore", server.port);
    fetcher(dir.path(), FetchOptions::default()).get(&url).await.unwrap();
    fetcher(dir.path(), FetchOptions::default()).get(&url).await.unwrap();
    assert_eq!(server.requests.load(Ordering::SeqCst), 2);
    assert!(!server.headers.lock().unwrap().iter().any(|h| h.contains("if-none-match")));
}

#[test]
fn canonical_urls_drop_fragments_and_tracking_parameters_only() {
    let url = fetch::canonical("https://example.com/a?id=3&utm_medium=x&page=2&gclid=q#top").unwrap();
    assert_eq!(url.as_str(), "https://example.com/a?id=3&page=2");
    assert_eq!(fetch::canonical("https://example.com/a?utm_source=x").unwrap().as_str(), "https://example.com/a");
}

#[test]
fn text_types_are_recognized() {
    for kind in ["text/html; charset=utf-8", "application/json", "application/ld+json", "text/markdown", ""] {
        assert!(fetch::textual(kind), "{kind}");
    }
    for kind in ["image/png", "video/mp4", "application/pdf", "application/octet-stream", "application/zip"] {
        assert!(!fetch::textual(kind), "{kind}");
    }
}

#[test]
fn html_extraction_survives_malformed_markup() {
    assert_eq!(fetch::html_to_text("<p>open <b>bold"), "open bold");
    assert_eq!(fetch::html_to_text("<script>never closed"), "");
    assert_eq!(fetch::html_to_text("a &unknown; b &#xZZ; c &#128512;"), "a &unknown; b &#xZZ; c \u{1F600}");
    assert_eq!(fetch::html_to_text("<!-- hidden -->shown<"), "shown");
}
