//! Tests of chats: concurrent updates, titles, renames, pins, forks, archiving, sealed attachments and the encrypted
//! session log.

use cascade_cli::session;
use std::sync::Arc;

#[test]
fn concurrent_updates_do_not_lose_messages_or_index_entries() {
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = Arc::new(dir.path().to_path_buf());
    let first = session::new("New chat", None, "chat");
    let second = session::new("New chat", None, "code");
    session::save(&workspace, &first).unwrap();
    session::save(&workspace, &second).unwrap();
    let threads: Vec<_> = (0..16)
        .map(|i| {
            let workspace = Arc::clone(&workspace);
            let id = if i % 2 == 0 { first.id.clone() } else { second.id.clone() };
            std::thread::spawn(move || {
                for j in 0..10 {
                    session::update(&workspace, &id, |s| session::append(s, "user", format!("{i}-{j}"))).unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(session::load(&workspace, &first.id).unwrap().messages.len(), 80);
    assert_eq!(session::load(&workspace, &second.id).unwrap().messages.len(), 80);
    assert_eq!(session::list(&workspace).unwrap().len(), 2);
}

#[test]
fn default_titles_are_derived_from_the_first_user_message() {
    let mut s = session::new("New chat", None, "chat");
    session::append(&mut s, "user", "\n   How do I profile a Rust service under load and find lock contention?\nmore");
    session::retitle_if_default(&mut s);
    assert_eq!(s.title, "How do I profile a Rust service under load and f…");
    let mut named = session::new("Release notes", None, "chat");
    session::append(&mut named, "user", "hello");
    session::retitle_if_default(&mut named);
    assert_eq!(named.title, "Release notes");
}

#[test]
fn conversations_can_be_renamed_pinned_forked_and_deleted() {
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = dir.path();
    let mut original = session::new("New chat", Some("local:model".into()), "chat");
    session::append(&mut original, "user", "hello");
    session::save(workspace, &original).unwrap();

    assert!(session::rename(workspace, &original.id, "   ").is_err());
    let renamed = session::rename(workspace, &original.id, "  Planning\u{7} notes ").unwrap();
    assert_eq!(renamed.title, "Planning notes");
    assert!(session::set_pinned(workspace, &original.id, true).unwrap().pinned);
    let listed = session::list(workspace).unwrap();
    assert!(listed[0].pinned);

    let fork = session::fork(workspace, &original.id, None).unwrap();
    assert_ne!(fork.id, original.id);
    assert_eq!(fork.title, "Planning notes (fork)");
    assert!(!fork.pinned);
    assert_eq!(fork.messages.len(), 1);
    let moved = session::fork(workspace, &original.id, Some("code")).unwrap();
    assert_eq!((moved.mode.as_str(), moved.title.as_str()), ("code", "Planning notes"));
    assert_eq!(session::list(workspace).unwrap().len(), 3);

    session::delete(workspace, &fork.id).unwrap();
    assert!(session::load(workspace, &fork.id).is_err());
    assert!(session::delete(workspace, &fork.id).is_err());
    assert_eq!(session::export_all(workspace).unwrap().len(), 2);
    assert_eq!(session::delete_all(workspace).unwrap(), 2);
    assert!(session::list(workspace).unwrap().is_empty());
}

#[test]
fn archived_chats_leave_the_list_and_forks_can_start_from_any_message() {
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = dir.path();
    let mut chat = session::new("Trip", None, "chat");
    for (role, text) in [("user", "one"), ("assistant", "two"), ("user", "three"), ("assistant", "four")] {
        session::append(&mut chat, role, text);
    }
    session::save(workspace, &chat).unwrap();
    session::set_pinned(workspace, &chat.id, true).unwrap();

    let archived = session::set_archived(workspace, &chat.id, true).unwrap();
    assert!(archived.archived && !archived.pinned);
    assert!(session::list(workspace).unwrap().is_empty());
    assert_eq!(session::list_archived(workspace).unwrap()[0].id, chat.id);
    assert_eq!(session::export_all(workspace).unwrap().len(), 1);

    let branch = session::fork_from(workspace, &chat.id, 1).unwrap();
    assert_eq!(branch.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["one", "two"]);
    assert_eq!(branch.forked_from.as_deref(), Some(chat.id.as_str()));
    assert!(!branch.archived);
    assert!(session::fork_from(workspace, &chat.id, 4).is_err());
    assert_eq!(session::list(workspace).unwrap().len(), 1);

    session::set_archived(workspace, &chat.id, false).unwrap();
    assert_eq!(session::list(workspace).unwrap().len(), 2);
    assert!(session::markdown(&branch).contains("## You\n\none"));
}

#[test]
fn deleting_a_chat_keeps_only_its_prompts_in_the_scrapbox() {
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = dir.path();
    let mut code = session::new("Parser rewrite", None, "code");
    session::append(&mut code, "user", "Try a streaming tokenizer\nwith a small buffer");
    session::append(&mut code, "assistant", "secret answer body");
    session::save(workspace, &code).unwrap();
    let mut chat = session::new("Plain", None, "chat");
    session::append(&mut chat, "user", "a chat idea");
    session::save(workspace, &chat).unwrap();
    let mut temporary = session::new("Temporary", None, "chat");
    temporary.temporary = true;
    session::append(&mut temporary, "user", "not kept");
    session::save(workspace, &temporary).unwrap();

    session::delete(workspace, &code.id).unwrap();
    session::delete(workspace, &chat.id).unwrap();
    session::delete(workspace, &temporary.id).unwrap();
    let ideas = cascade_cli::scrapbox::ideas(workspace).unwrap();
    assert_eq!(ideas.len(), 2);
    assert!(ideas.iter().any(|p| p.text.contains("From a deleted chat") && p.text.contains("> a chat idea")));
    let page = ideas.into_iter().find(|p| p.text.contains("deleted code chat")).unwrap();
    assert!(page.title.starts_with("Ideas: Parser rewrite"));
    assert!(page.text.contains("> Try a streaming tokenizer\n> with a small buffer"));
    assert!(!page.text.contains("secret answer body"));
    assert!(page.links().iter().any(|l| l == cascade_cli::scrapbox::IDEAS_PAGE));

    cascade_cli::features::set(workspace, "privacy.scrapbox_ideas", false).unwrap();
    let mut other = session::new("Other", None, "code");
    session::append(&mut other, "user", "gone");
    session::save(workspace, &other).unwrap();
    session::delete(workspace, &other.id).unwrap();
    assert_eq!(cascade_cli::scrapbox::list(workspace).unwrap().len(), 2);
}

#[test]
fn attachments_are_sealed_on_disk_and_expanded_for_the_model() {
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = dir.path();
    let bytes = b"\x89PNG not really an image but private bytes".to_vec();
    let id = session::save_blob(workspace, &bytes).unwrap();
    let on_disk = std::fs::read(workspace.join(".cascade").join("attachments").join(&id)).unwrap();
    assert!(!on_disk.windows(13).any(|w| w == b"private bytes"));
    assert_eq!(&session::load_blob(workspace, &id).unwrap()[..], &bytes[..]);
    assert!(session::load_blob(workspace, "../escape").is_err());

    let mut message = session::Message::new("user", "Summarize these");
    message.files.push(session::Attachment {
        name: "a\"b.txt".into(),
        kind: "file".into(),
        text: Some("alpha".into()),
        blob: None,
        media_type: None,
    });
    message.files.push(session::Attachment {
        name: "photo[1].png".into(),
        kind: "image".into(),
        text: None,
        blob: Some(id),
        media_type: Some("image/png".into()),
    });
    let expanded = session::expanded_content(&message);
    assert_eq!(expanded, "Summarize these\n\n<file name=\"a'b.txt\">\nalpha\n</file>\n\n[attached image: photo1.png]");
}

#[test]
fn base64_round_trips_and_rejects_malformed_input() {
    use cascade_cli::api::{base64, base64_decode};
    for sample in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar", &[0u8, 255, 128, 7][..]] {
        assert_eq!(base64_decode(&base64(sample)).unwrap(), sample);
    }
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert!(base64_decode("Zm9").is_err());
    assert!(base64_decode("Zm=v").is_err());
    assert!(base64_decode("Zm8=Zm8=").is_err());
    assert!(base64_decode("Zm9*").is_err());
}

#[test]
fn the_session_log_is_append_only_encrypted_searchable_and_follows_forks() {
    use cascade_cli::session::events::{self, Event, Kind};
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = dir.path();
    let mut chat = session::new("New chat", None, "chat");
    session::append(&mut chat, "user", "how do I bind DNS over HTTPS?");
    session::save(workspace, &chat).unwrap();

    assert_eq!(
        events::append(workspace, &chat.id, Event::new(Kind::UserMessage, "composer", "how do I bind DNS over HTTPS?"))
            .unwrap(),
        0
    );
    assert_eq!(
        events::append(
            workspace,
            &chat.id,
            Event::new(Kind::SystemPrompt, "chat", "you are cascade").by_model("local:test")
        )
        .unwrap(),
        1
    );
    events::append(
        workspace,
        &chat.id,
        Event::new(Kind::ToolRequest, "web_search", "resolver comparison [ran automatically]"),
    )
    .unwrap();
    let log = events::read(workspace, &chat.id, 0, 100).unwrap();
    assert_eq!(log.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![0, 1, 2]);
    assert_eq!(log[1].model.as_deref(), Some("local:test"));
    assert_eq!(events::read(workspace, &chat.id, 2, 100).unwrap().len(), 1);

    let raw = std::fs::read(workspace.join(".cascade").join("events").join(format!("{}.log", chat.id))).unwrap();
    assert!(!raw.windows(12).any(|w| w == b"you are cascade"));

    let long = "x".repeat(events::MAX_TEXT_CHARS * 2);
    events::append(workspace, &chat.id, Event::new(Kind::ModelReply, "complete", &long)).unwrap();
    let clipped = events::read(workspace, &chat.id, 3, 10).unwrap();
    assert_eq!(clipped[0].text.chars().count(), events::MAX_TEXT_CHARS + 1);
    assert_eq!(clipped[0].bytes, Some(long.len() as u64));

    let hits = events::search(workspace, "over HTTPS", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].session_id, chat.id);
    assert!(hits[0].snippet.contains("DNS over HTTPS"));
    assert!(events::search(workspace, "resolver comparison", 10).unwrap()[0].kind.contains("tool"));
    assert!(events::search(workspace, "nothing here at all", 10).unwrap().is_empty());
    assert!(events::search(workspace, "x", 10).is_err());

    let fork = session::fork(workspace, &chat.id, None).unwrap();
    assert_eq!(events::read(workspace, &fork.id, 0, 100).unwrap().len(), 4);
    session::delete(workspace, &chat.id).unwrap();
    assert!(events::read(workspace, &chat.id, 0, 100).unwrap().is_empty());
    assert_eq!(events::read(workspace, &fork.id, 0, 100).unwrap().len(), 4);
}

#[test]
fn a_summary_replaces_the_earlier_turns_in_the_model_context() {
    let mut chat = session::new("New chat", None, "chat");
    session::append(&mut chat, "user", "first question");
    session::append(&mut chat, "assistant", "first answer");
    chat.messages.push(session::Message::new(session::SUMMARY_ROLE, "earlier: the user asked about DNS"));
    session::append(&mut chat, "user", "and now?");
    let context = session::context_after_summary(&chat.messages);
    assert_eq!(context.len(), 2);
    assert_eq!(context[0].role, "user");
    assert!(context[0].content.starts_with("Summary of the earlier part"));
    assert_eq!(context[1].content, "and now?");
    let plain = session::context_after_summary(&chat.messages[..2]);
    assert_eq!(plain.len(), 2);
    assert!(session::transcript(&chat.messages).contains("earlier summary: earlier: the user asked about DNS"));
}

#[test]
fn temporary_chats_stay_out_of_the_list_and_pins_are_saved_with_the_message() {
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = dir.path();
    let kept = session::new("Kept", None, "chat");
    let mut gone = session::new("Gone", None, "chat");
    gone.temporary = true;
    session::save(workspace, &kept).unwrap();
    session::save(workspace, &gone).unwrap();
    assert_eq!(
        session::list(workspace).unwrap().iter().map(|s| s.id.clone()).collect::<Vec<_>>(),
        vec![kept.id.clone()]
    );
    assert!(session::load(workspace, &gone.id).unwrap().temporary);

    session::update(workspace, &kept.id, |s| {
        session::append(s, "user", "first question");
        session::append(s, "assistant", "first answer");
    })
    .unwrap();
    let chapter = session::Pin { kind: session::PinKind::Chapter, title: "  Setup\n".into() };
    let pinned = session::pin_message(workspace, &kept.id, 1, Some(chapter)).unwrap();
    assert_eq!(pinned.messages[1].pin, Some(session::Pin { kind: session::PinKind::Chapter, title: "Setup".into() }));
    assert_eq!(
        session::load(workspace, &kept.id).unwrap().messages[1].pin.as_ref().map(|p| p.kind),
        Some(session::PinKind::Chapter)
    );
    let unpinned = session::pin_message(workspace, &kept.id, 1, None).unwrap();
    assert!(unpinned.messages[1].pin.is_none());

    assert_eq!(session::purge_temporary(workspace).unwrap(), 1);
    assert!(session::load(workspace, &gone.id).is_err());
    assert!(session::load(workspace, &kept.id).is_ok());
}

#[test]
fn deleting_a_project_keeps_what_it_was_about() {
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = dir.path();
    let project = cascade_cli::projects::create(workspace, "Garden planner", "Plan beds by season").unwrap();
    cascade_cli::projects::add_file(workspace, &project.id, "plants.txt", "tomato, basil").unwrap();
    cascade_cli::projects::remove(workspace, &project.id).unwrap();
    let ideas = cascade_cli::scrapbox::ideas(workspace).unwrap();
    assert_eq!(ideas.len(), 1);
    assert!(ideas[0].title.starts_with("Ideas: project Garden planner"));
    assert!(ideas[0].text.contains("> Plan beds by season") && ideas[0].text.contains("- plants.txt"));
    assert!(!ideas[0].text.contains("tomato"));
}
