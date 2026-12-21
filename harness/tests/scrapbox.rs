//! Tests of the scrapbox: links and tags outside code, backlinks, related pages, renames and search.

use cascade_cli::scrapbox;

#[test]
fn bracket_links_and_tags_are_found_outside_code() {
    let text = "See [Rust] and [[Borrow Checker]] plus #ownership.\n[https://example.com] [* bold] [Rust]\n```\n[not a link]\n```\n[Link with url https://x.example]";
    assert_eq!(scrapbox::links(text), vec!["Rust", "Borrow Checker", "ownership"]);
    assert_eq!(scrapbox::normalize("  Borrow_Checker "), "borrow checker");
}

#[test]
fn pages_link_backlink_relate_rename_and_search() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    scrapbox::put(ws, "Rust", "A language about [Ownership] and [Speed].").unwrap();
    scrapbox::put(ws, "Ownership", "Every value has one owner. See [Borrowing].").unwrap();
    scrapbox::put(ws, "C++", "Also cares about [Speed].").unwrap();
    scrapbox::put(ws, "Zig", "Fast too. [Speed]").unwrap();
    assert!(!String::from_utf8_lossy(&std::fs::read(ws.join(".cascade/scrapbox")).unwrap()).contains("owner"));

    let graph = scrapbox::graph(ws, "rust").unwrap();
    assert_eq!(graph.links.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), vec!["Ownership"]);
    assert_eq!(graph.empty_links, vec!["Speed"]);
    let peers: Vec<&str> = graph.related["Speed"].iter().map(|s| s.title.as_str()).collect();
    assert_eq!(peers, vec!["C++", "Zig"]);
    let own = scrapbox::graph(ws, "Ownership").unwrap();
    assert_eq!(own.backlinks[0].title, "Rust");
    assert!(scrapbox::graph(ws, "Speed").unwrap().page.is_none());
    assert_eq!(scrapbox::graph(ws, "Speed").unwrap().backlinks.len(), 3);

    let first = scrapbox::get(ws, "rust").unwrap().created;
    scrapbox::put(ws, "RUST", "Now about [Ownership] only.").unwrap();
    assert_eq!(scrapbox::get(ws, "Rust").unwrap().created, first);

    assert_eq!(scrapbox::rename(ws, "Ownership", "Ownership model", true).unwrap(), 1);
    assert!(scrapbox::get(ws, "Rust").unwrap().text.contains("[Ownership model]"));
    assert!(scrapbox::rename(ws, "Zig", "Rust", false).is_err());

    assert_eq!(scrapbox::search(ws, "owner", 5).unwrap()[0].title, "Ownership model");
    scrapbox::pin(ws, "Zig", true).unwrap();
    assert_eq!(scrapbox::list(ws).unwrap()[0].title, "Zig");
    scrapbox::delete(ws, "Zig").unwrap();
    assert!(scrapbox::get(ws, "Zig").is_err());
    assert!(scrapbox::put(ws, "[]", "x").is_err());
}
