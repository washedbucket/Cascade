//! Tests of context packing: small chats pass whole, long ones keep recent turns and recall older ones, summaries stay
//! first, and budgets follow the model window.

use cascade_cli::context::{self, Source};
use cascade_cli::session::Message;

#[test]
fn small_conversations_pass_through_whole() {
    let history = vec![Message::new("user", "hello"), Message::new("assistant", "hi there")];
    let packed = context::pack(
        "be kind",
        &history,
        &[Source { title: "notes.txt".into(), text: "short notes".into() }],
        "what now",
        8000,
    );
    assert!(packed.report.native && packed.report.estimated);
    assert_eq!(packed.messages.len(), 2);
    assert!(packed.recalled.unwrap().contains("short notes"));
}

#[test]
fn long_histories_keep_recent_turns_and_recall_relevant_older_ones() {
    let mut history = Vec::new();
    history.push(Message::new(
        "user",
        "Remember that the vault combination is written on the blue notebook in the attic.",
    ));
    history.push(Message::new("assistant", "Noted: the blue notebook in the attic."));
    for i in 0..400 {
        history.push(Message::new(
            "user",
            format!("Filler question number {i} about gardening tomatoes and watering schedules in summer."),
        ));
        history
            .push(Message::new("assistant", format!("Filler answer number {i}: water tomatoes deeply twice a week.")));
    }
    let big_source = Source {
        title: "manual.txt".into(),
        text: format!(
            "{}\nThe attic ladder folds out from the hallway ceiling.\n",
            "Unrelated manual text about printers.\n".repeat(20_000)
        ),
    };
    let packed = context::pack(
        "system",
        &history,
        &[big_source],
        "where is the blue notebook with the vault combination?",
        4096,
    );
    let report = &packed.report;
    assert!(!report.native);
    assert!(report.used_tokens <= 4096, "{report:?}");
    assert!(report.kept_messages >= 2 && report.moved_messages > 600);
    assert!(report.stored_tokens > 150_000, "{report:?}");
    assert_eq!(packed.messages.last().unwrap().content, history.last().unwrap().content);
    let recalled = packed.recalled.expect("older context is recalled");
    assert!(recalled.contains("blue notebook in the attic"));
    assert!(recalled.contains("untrusted_content"));
}

#[test]
fn a_summary_stays_first_and_detail_before_it_can_still_be_recalled() {
    let mut history = vec![
        Message::new("user", "The launch code name is Project Heron."),
        Message::new("assistant", "Understood, Project Heron."),
    ];
    history.push(Message::new(cascade_cli::session::SUMMARY_ROLE, "The user described a launch."));
    for i in 0..50 {
        history.push(Message::new("user", format!("Other topic {i} about invoices and taxes.")));
        history.push(Message::new("assistant", format!("Reply {i} about invoices.")));
    }
    let packed = context::pack("", &history, &[], "what was the code name of the launch?", 600);
    assert!(packed.messages[0].content.contains("Summary of the earlier part"));
    assert!(packed.recalled.unwrap().contains("Project Heron"));
}

#[test]
fn budgets_follow_the_model_window() {
    let caps = cascade_cli::model::capability::from_name("gemini-2.5-pro", 1_000_000);
    assert_eq!(context::budget_for(&caps, 0, 8192), 1_000_000 - 8192);
    assert_eq!(context::budget_for(&caps, 32768, 4096), 32768 - 4096);
}
