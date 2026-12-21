//! Tests of the vault: chats encrypted on disk, a fresh key per record, tamper detection, purpose binding, migration
//! and recovery files.

use cascade_cli::{session, vault};
use std::fs;

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

#[test]
fn chats_are_encrypted_on_disk_and_read_back() {
    let dir = extras::tmp::tempdir().unwrap();
    let mut chat = session::new("Quarterly salary review", None, "chat");
    session::append(&mut chat, "user", "my card ends in 4417 and the launch code is tangerine");
    session::save(dir.path(), &chat).unwrap();
    let file = session::dir(dir.path()).join(format!("{}.chat", chat.id));
    let bytes = fs::read(&file).unwrap();
    assert!(vault::is_sealed(&bytes));
    assert!(!contains(&bytes, b"tangerine"));
    assert!(!contains(&bytes, b"4417"));
    let index = fs::read(dir.path().join(".cascade").join("sessions.index.vault")).unwrap();
    assert!(!contains(&index, b"salary"));
    assert!(!dir.path().join(".cascade").join("sessions.index.json").exists());
    let loaded = session::load(dir.path(), &chat.id).unwrap();
    assert_eq!(loaded.messages[0].content, "my card ends in 4417 and the launch code is tangerine");
    assert_eq!(session::list(dir.path()).unwrap()[0].title, "Quarterly salary review");
}

#[test]
fn every_chat_and_every_save_uses_a_different_record_key() {
    let dir = extras::tmp::tempdir().unwrap();
    let first = session::new("same", None, "chat");
    let mut second = first.clone();
    second.id = session::new("same", None, "chat").id;
    session::save(dir.path(), &first).unwrap();
    session::save(dir.path(), &second).unwrap();
    let read = |id: &str| fs::read(session::dir(dir.path()).join(format!("{id}.chat"))).unwrap();
    let a = read(&first.id);
    let b = read(&second.id);
    assert_ne!(a[8..80], b[8..80]);
    session::save(dir.path(), &first).unwrap();
    let again = read(&first.id);
    assert_ne!(a[8..80], again[8..80]);
    assert_ne!(a[80..], again[80..]);
}

#[test]
fn tampered_chats_fail_authentication() {
    let dir = extras::tmp::tempdir().unwrap();
    let mut chat = session::new("tamper", None, "chat");
    session::append(&mut chat, "user", "hello");
    session::save(dir.path(), &chat).unwrap();
    let file = session::dir(dir.path()).join(format!("{}.chat", chat.id));
    let mut bytes = fs::read(&file).unwrap();
    let last = bytes.len() - 20;
    bytes[last] ^= 0x01;
    fs::write(&file, &bytes).unwrap();
    let error = session::load(dir.path(), &chat.id).unwrap_err();
    assert!(format!("{error:#}").contains("authentication"));
    bytes.truncate(40);
    fs::write(&file, &bytes).unwrap();
    assert!(session::load(dir.path(), &chat.id).is_err());
}

#[test]
fn a_chat_file_cannot_be_swapped_under_another_id() {
    let dir = extras::tmp::tempdir().unwrap();
    let mut victim = session::new("victim", None, "chat");
    session::append(&mut victim, "user", "secret");
    let decoy = session::new("decoy", None, "chat");
    session::save(dir.path(), &victim).unwrap();
    session::save(dir.path(), &decoy).unwrap();
    let path = |id: &str| session::dir(dir.path()).join(format!("{id}.chat"));
    fs::copy(path(&victim.id), path(&decoy.id)).unwrap();
    assert!(session::load(dir.path(), &decoy.id).is_err());
}

#[test]
fn records_are_bound_to_their_purpose() {
    let key = [7u8; vault::KEY_BYTES];
    let sealed = vault::seal(&key, "chat", "abc", b"payload").unwrap();
    assert_eq!(&*vault::open(&key, "chat", "abc", &sealed).unwrap(), b"payload");
    assert!(vault::open(&key, "chat-index", "abc", &sealed).is_err());
    assert!(vault::open(&key, "chat", "abd", &sealed).is_err());
    assert!(vault::open(&[8u8; vault::KEY_BYTES], "chat", "abc", &sealed).is_err());
    assert!(vault::open(&key, "chat", "abc", b"not a record").is_err());
}

#[test]
fn plaintext_chats_migrate_without_loss() {
    let dir = extras::tmp::tempdir().unwrap();
    let sessions = session::dir(dir.path());
    fs::create_dir_all(&sessions).unwrap();
    let mut legacy = session::new("Legacy chat", None, "chat");
    session::append(&mut legacy, "user", "written before encryption");
    fs::write(sessions.join(format!("{}.json", legacy.id)), serde_json::to_vec(&legacy).unwrap()).unwrap();
    fs::write(dir.path().join(".cascade").join("sessions.index.json"), b"[]").unwrap();
    fs::write(sessions.join("broken.json"), b"{ not json").unwrap();

    let listed = session::list(dir.path()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].title, "Legacy chat");
    assert!(!sessions.join(format!("{}.json", legacy.id)).exists());
    assert!(sessions.join(format!("{}.chat", legacy.id)).exists());
    assert!(!dir.path().join(".cascade").join("sessions.index.json").exists());
    assert!(sessions.join("broken.json").exists());
    let loaded = session::load(dir.path(), &legacy.id).unwrap();
    assert_eq!(loaded.messages[0].content, "written before encryption");
}

#[test]
fn recovery_files_restore_chats_into_a_fresh_workspace() {
    let original = extras::tmp::tempdir().unwrap();
    let mut chat = session::new("portable", None, "chat");
    session::append(&mut chat, "user", "survives a reinstall");
    session::save(original.path(), &chat).unwrap();
    let recovery = vault::export_recovery(original.path(), "correct horse battery staple").unwrap();
    assert!(!contains(
        &recovery,
        &fs::read(original.path().join(".cascade").join("vault").join("master.key")).unwrap()[9..]
    ));

    let restored = extras::tmp::tempdir().unwrap();
    fs::create_dir_all(session::dir(restored.path())).unwrap();
    fs::copy(
        session::dir(original.path()).join(format!("{}.chat", chat.id)),
        session::dir(restored.path()).join(format!("{}.chat", chat.id)),
    )
    .unwrap();
    assert!(vault::import_recovery(restored.path(), &recovery, "wrong passphrase!!").is_err());
    assert_eq!(
        vault::import_recovery(restored.path(), &recovery, "correct horse battery staple").unwrap(),
        vault::RestoreOutcome::Restored
    );
    assert_eq!(session::load(restored.path(), &chat.id).unwrap().messages[0].content, "survives a reinstall");
    assert_eq!(
        vault::import_recovery(restored.path(), &recovery, "correct horse battery staple").unwrap(),
        vault::RestoreOutcome::AlreadyPresent
    );
}

#[test]
fn restore_never_overwrites_a_different_vault_key() {
    let first = extras::tmp::tempdir().unwrap();
    let second = extras::tmp::tempdir().unwrap();
    session::save(first.path(), &session::new("a", None, "chat")).unwrap();
    session::save(second.path(), &session::new("b", None, "chat")).unwrap();
    let key_path = second.path().join(".cascade").join("vault").join("master.key");
    let before = fs::read(&key_path).unwrap();
    let recovery = vault::export_recovery(first.path(), "another long passphrase").unwrap();
    assert!(vault::import_recovery(second.path(), &recovery, "another long passphrase").is_err());
    assert_eq!(fs::read(&key_path).unwrap(), before);
}

#[test]
fn short_recovery_passphrases_are_refused() {
    let dir = extras::tmp::tempdir().unwrap();
    assert!(vault::export_recovery(dir.path(), "short").is_err());
}
