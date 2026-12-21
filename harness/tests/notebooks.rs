//! Tests of notebooks: sealed sources and notes, passage search, and bounded splitting.

use cascade_cli::notebooks::{self, SourceKind};

#[test]
fn notebooks_keep_sealed_sources_notes_and_find_the_right_passages() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let book = notebooks::create(ws, "  Rust and cascade  ").unwrap();
    assert_eq!(book.title, "Rust and cascade");

    let rust = notebooks::add_text(
        ws,
        &book.id,
        "Rust notes",
        SourceKind::Text,
        "typed",
        "Rust has ownership and borrowing.\nThe borrow checker prevents data races.\n",
        Vec::new(),
    )
    .unwrap();
    let cascade = notebooks::add_text(
        ws,
        &book.id,
        "Weather",
        SourceKind::Text,
        "typed",
        "Cascade forms when water vapor freezes in clouds.\nFresh cascade reflects most sunlight.\n",
        Vec::new(),
    )
    .unwrap();
    std::fs::write(ws.join("paper.md"), "# Glaciers\nGlaciers form from compacted cascade over many years.\n").unwrap();
    let paper = notebooks::add_document(ws, &book.id, &ws.join("paper.md")).unwrap();
    assert_eq!((paper.kind, paper.title.as_str()), (SourceKind::Document, "paper.md"));
    assert!(notebooks::add_text(ws, &book.id, "empty", SourceKind::Text, "", "  \n", Vec::new()).is_err());

    let raw = std::fs::read(ws.join(".cascade/notebooks").join(&book.id).join(format!("s-{}", rust.id))).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("borrow checker"));
    assert!(notebooks::source_text(ws, &book.id, &rust.id).unwrap().contains("borrow checker"));

    let book = notebooks::get(ws, &book.id).unwrap();
    let found = notebooks::retrieve(ws, &book, "how does the borrow checker work", 2).unwrap();
    assert_eq!(found[0].source, rust.id);
    let found = notebooks::retrieve(ws, &book, "compacted cascade glaciers", 2).unwrap();
    assert_eq!(found[0].source, paper.id);

    notebooks::set_source(ws, &book.id, &paper.id, false).unwrap();
    let book = notebooks::get(ws, &book.id).unwrap();
    assert!(notebooks::retrieve(ws, &book, "glaciers", 3).unwrap().iter().all(|p| p.source != paper.id));
    let (context, cut) = notebooks::context_for(ws, &book, 40).unwrap();
    assert!(cut && context.contains("## Rust notes") && context.contains("## Weather"));

    let citations = notebooks::cited("Cascade freezes [2]. Rust is safe [1, 2] and [9] is not real.", &found);
    assert_eq!(citations.iter().map(|c| c.number).collect::<Vec<_>>(), vec![1, 2]);

    notebooks::add_note(ws, &book.id, "My note", "remember this", None).unwrap();
    notebooks::remove_source(ws, &book.id, &cascade.id).unwrap();
    let book = notebooks::get(ws, &book.id).unwrap();
    assert_eq!((book.sources.len(), book.notes.len()), (2, 1));
    assert_eq!(notebooks::list(ws).len(), 1);
    assert!(notebooks::get(ws, "../../x").is_err());
    notebooks::delete(ws, &book.id).unwrap();
    assert!(notebooks::list(ws).is_empty());
}

#[test]
fn long_text_is_split_into_bounded_passages() {
    let source = notebooks::Source {
        id: "0123456789abcdef".into(),
        title: "t".into(),
        kind: SourceKind::Text,
        origin: String::new(),
        chars: 0,
        added: chrono::Utc::now(),
        enabled: true,
        warnings: Vec::new(),
    };
    let text = format!("{}\n{}\nshort tail\n", "a".repeat(3000), "b ".repeat(400));
    let parts = notebooks::passages(&text, &source);
    assert!(parts.len() >= 4);
    assert!(parts.iter().all(|p| p.text.chars().count() <= 1200));
    assert!(parts.last().unwrap().text.contains("short tail"));
}
