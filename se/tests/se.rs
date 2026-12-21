//! Tests of SE's core: the filter engine, result filtering, history, settings cookies and feed parsing.

use se::{
    self, Blocked, Category, Item, Query, Settings, filters, filters::Category as ListCategory, filters::Resource,
    history, lists, popular,
};

fn request<'a>(url: &'a str, host: &'a str, source: Option<&'a str>, kind: Resource) -> filters::Request<'a> {
    filters::Request { url, host, source_host: source, kind }
}

const LIST: &str = r#"! Title: test list
[Adblock Plus 2.0]
||ads.example.com^
||tracker.net^$third-party
/banner/*/ad_$image
|https://exact.example/start
@@||ads.example.com/allowed^
||cdn.example.org/pixel.gif$important
@@||cdn.example.org^
||x.com^$script,domain=news.site|~good.news.site
example.com##.sponsored
##.ad-banner
0.0.0.0 hosts-blocked.example
127.0.0.1 localhost
/regex[0-9]+/
||weird.example^$unknownoption
"#;

#[test]
fn the_filter_engine_understands_ublock_style_lists() {
    let mut engine = filters::Engine::new();
    engine.load(LIST, ListCategory::Ads);
    assert_eq!(engine.stats.skipped, 2);
    let check = |url: &str, host: &str, source: Option<&str>, kind: Resource| {
        engine.check(&request(url, host, source, kind)).blocked
    };
    assert!(check("https://ads.example.com/x.js", "ads.example.com", None, Resource::Script));
    assert!(check("https://sub.ads.example.com/x.js", "sub.ads.example.com", None, Resource::Script));
    assert!(!check("https://notads.example.com/x.js", "notads.example.com", None, Resource::Script));
    assert!(!check("https://ads.example.com/allowed", "ads.example.com", None, Resource::Script));
    assert!(check("https://tracker.net/t.js", "tracker.net", Some("shop.com"), Resource::Script));
    assert!(!check("https://tracker.net/t.js", "tracker.net", Some("tracker.net"), Resource::Script));
    assert!(!check("https://www.tracker.net/t.js", "www.tracker.net", Some("tracker.net"), Resource::Script));
    assert!(check("https://img.site/banner/big/ad_1.png", "img.site", None, Resource::Image));
    assert!(!check("https://img.site/banner/big/ad_1.png", "img.site", None, Resource::Script));
    assert!(check("https://exact.example/start/page", "exact.example", None, Resource::Document));
    assert!(!check("https://other.site/?u=https://exact.example/start", "other.site", None, Resource::Document));
    assert!(check("https://cdn.example.org/pixel.gif", "cdn.example.org", None, Resource::Image));
    assert!(!check("https://cdn.example.org/app.js", "cdn.example.org", None, Resource::Script));
    assert!(check("https://x.com/w.js", "x.com", Some("news.site"), Resource::Script));
    assert!(!check("https://x.com/w.js", "x.com", Some("good.news.site"), Resource::Script));
    assert!(!check("https://x.com/w.js", "x.com", Some("other.site"), Resource::Script));
    assert!(check("https://hosts-blocked.example/", "hosts-blocked.example", None, Resource::Document));
    assert!(!check("http://localhost/", "localhost", None, Resource::Document));
    assert!(engine.cosmetic_for("www.example.com").contains(&".sponsored".to_string()));
    assert!(engine.cosmetic_for("other.org").contains(&".ad-banner".to_string()));
    assert!(!engine.cosmetic_for("other.org").contains(&".sponsored".to_string()));

    let mut danger = filters::Engine::new();
    danger.load("||phish.example^\n@@||phish.example^", ListCategory::Phishing);
    let verdict = danger.check(&request("https://phish.example/login", "phish.example", None, Resource::Document));
    assert!(verdict.blocked && verdict.category == Some(ListCategory::Phishing));
    assert!(filters::third_party("cdn.bbc.co.uk", "www.example.com"));
    assert!(!filters::third_party("static.bbc.co.uk", "www.bbc.co.uk"));
}

#[test]
fn a_large_list_checks_quickly() {
    let mut text = String::new();
    for i in 0..60_000 {
        text.push_str(&format!("||host{i}.example^\n/path{i}/tracker$script\n"));
    }
    let mut engine = filters::Engine::new();
    engine.load(&text, ListCategory::Trackers);
    let started = std::time::Instant::now();
    let mut blocked = 0;
    for i in 0..5_000 {
        let url = format!("https://site{i}.org/path{}/tracker?x=1", i * 7);
        if engine.check(&request(&url, &format!("site{i}.org"), None, Resource::Script)).blocked {
            blocked += 1;
        }
    }
    assert_eq!(blocked, 5_000);
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
}

fn item(url: &str) -> Item {
    se::engines::item("t".into(), url.into(), "s".into(), "test")
}

#[test]
fn results_are_filtered_by_lists_blocked_sites_and_popularity() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    lists::store(ws, "cascade-ads", "||ads.example^\n").unwrap();
    lists::store(ws, "phishing", "||evil-bank.example^\n").unwrap();
    lists::set_custom_rules(ws, "||custom.example^").unwrap();
    let mut settings = Settings {
        blocked_sites: vec!["https://www.pinterest.com/pin/1".into(), "quora.com".into()],
        ..Settings::default()
    };
    settings = se::save_settings(ws, &settings).unwrap();
    assert_eq!(settings.blocked_sites, vec!["pinterest.com".to_string(), "quora.com".to_string()]);
    assert!(
        se::save_settings(ws, &Settings { blocked_sites: vec!["not a site".into()], ..Settings::default() }).is_err()
    );
    popular::store_csv(ws, "1,google.com\n2,youtube.com\n3,wikipedia.org\n").unwrap();
    assert_eq!(popular::rank(ws, "www.youtube.com"), Some(2));
    assert_eq!(popular::rank(ws, "en.wikipedia.org"), Some(3));
    assert_eq!(popular::rank(ws, "tiny.blog"), None);

    let raw = std::fs::read(ws.join(".cascade").join("se").join("settings.sealed")).unwrap();
    assert!(!raw.windows(9).any(|w| w == b"quora.com"));

    let items = vec![
        item("https://ads.example/x"),
        item("https://evil-bank.example/login"),
        item("https://custom.example/"),
        item("https://pinterest.com/a"),
        item("https://uk.quora.com/q"),
        item("https://www.youtube.com/watch?v=1"),
        item("https://tiny.blog/post"),
    ];
    let mut blocked = Blocked::default();
    let kept = se::filter(ws, &settings, items.clone(), &mut blocked);
    assert_eq!(
        kept.iter().map(|i| i.url.as_str()).collect::<Vec<_>>(),
        vec!["https://www.youtube.com/watch?v=1", "https://tiny.blog/post"]
    );
    assert_eq!((blocked.ads, blocked.dangerous, blocked.your_sites), (1, 1, 3));

    let skipping =
        se::save_settings(ws, &Settings { skip_top: 2, block_dangerous: false, ..settings.clone() }).unwrap();
    let mut blocked = Blocked::default();
    let kept = se::filter(ws, &skipping, items, &mut blocked);
    assert_eq!(blocked.popular, 1);
    assert!(kept.iter().any(|i| i.url.contains("evil-bank") && i.flags.contains(&"dangerous".to_string())));
    assert!(!kept.iter().any(|i| i.url.contains("youtube")));

    let status = lists::status(ws);
    assert!(status.iter().any(|s| s.id == "cascade-ads" && s.enabled && s.stored_bytes > 0));
    lists::set_enabled(ws, "cascade-ads", false).unwrap();
    let mut blocked = Blocked::default();
    let kept = se::filter(ws, &skipping, vec![item("https://ads.example/x")], &mut blocked);
    assert_eq!(kept.len(), 1);
}

#[test]
fn history_is_sealed_and_suggests_similar_searches() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    for query in ["rust async runtime", "rust async runtime", "best pizza istanbul", "tokio runtime tutorial"] {
        history::record(ws, query, Category::All).unwrap();
    }
    let raw = std::fs::read(ws.join(".cascade").join("se").join("history.log")).unwrap();
    assert!(!raw.windows(5).any(|w| w == b"pizza"));
    let similar = history::similar(ws, "rust async runtimes", 5);
    assert_eq!(similar.first().map(String::as_str), Some("rust async runtime"));
    assert!(!similar.iter().any(|q| q.contains("pizza")));
    assert_eq!(history::list(ws, 10).unwrap().len(), 4);
    assert_eq!(history::forget(ws, Some("rust async runtime")).unwrap(), 2);
    assert_eq!(history::list(ws, 10).unwrap().len(), 2);
    history::forget(ws, None).unwrap();
    assert!(history::list(ws, 10).unwrap().is_empty());
    assert!(history::similarity("abc", "abc") > 0.99);
}

#[test]
fn settings_fit_in_a_small_cookie_and_reject_tampering() {
    let settings = Settings {
        blocked_sites: (0..50).map(|i| format!("site{i}.example")).collect(),
        skip_top: 1_000_000,
        ..Settings::default()
    };
    let cookie = se::encode_settings(&settings).unwrap();
    assert!(cookie.len() < 900, "{}", cookie.len());
    let back = se::decode_settings(&cookie).unwrap();
    assert_eq!(back.skip_top, 1_000_000);
    assert_eq!(back.blocked_sites.len(), 50);
    assert!(se::decode_settings("2.abc").is_err());
    assert!(se::decode_settings(&"1.".repeat(5000)).is_err());
    assert!(se::decode_settings("1.!!!!").is_err());
}

#[test]
fn feeds_and_prices_are_parsed_without_trusting_markup() {
    let rss = "<rss><channel><item><title><![CDATA[Rust 2.0 <b>released</b>]]></title><link>https://news.example/rust</link><description>&lt;p&gt;Big day&lt;/p&gt;</description><pubDate>Thu, 25 Sep 2026 10:00:00 GMT</pubDate><source url=\"x\">Example News</source></item><item><title>bad</title><link>javascript:alert(1)</link></item></channel></rss>";
    let items = se::engines::parse_rss(rss, "test");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Rust 2.0 released");
    assert_eq!(items[0].snippet, "Big day");
    assert_eq!(items[0].source.as_deref(), Some("Example News"));
    assert_eq!(se::engines::price("Now only $1,299.99 today").as_deref(), Some("$1,299.99"));
    assert_eq!(se::engines::price("Fiyat 1.250 TL").as_deref(), Some("1.250 TL"));
    assert!(se::engines::is_shop("https://www.amazon.co.uk/dp/1"));
    assert!(se::engines::is_shop("https://www.hepsiburada.com/x"));
    assert!(!se::engines::is_shop("https://notamazon.example/"));
    assert_eq!(Category::parse("Images").unwrap(), Category::Images);
}

#[tokio::test]
async fn searching_follows_the_network_policy() {
    let dir = extras::tmp::tempdir().unwrap();
    let error = se::search(dir.path(), &Query { text: "rust".into(), category: Category::News, ..Default::default() })
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("policy denied") || error.contains("every engine failed"), "{error}");
    assert!(se::search(dir.path(), &Query { text: "   ".into(), ..Default::default() }).await.is_err());
}
