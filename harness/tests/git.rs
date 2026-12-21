//! Tests of git tools: status, diff, commit, log and branches; secrets caught before commit and push; hooks and filters
//! never run; remotes under the network policy.

use cascade_cli::git;
use std::path::Path;

fn sh(dir: &Path, args: &[&str]) {
    let out = git_lib::cli::run(dir, args.iter().map(|a| a.to_string()).collect(), &[]);
    assert!(out.success(), "{args:?}: {}", out.error());
}

fn repo() -> extras::tmp::TempDir {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    sh(ws, &["init", "-q", "-b", "main"]);
    sh(ws, &["config", "user.name", "Test"]);
    sh(ws, &["config", "user.email", "test@example.invalid"]);
    sh(ws, &["config", "commit.gpgsign", "false"]);
    dir
}

#[tokio::test(flavor = "multi_thread")]
async fn status_diff_commit_log_and_branches() {
    let dir = repo();
    let ws = dir.path();
    assert!(git::log(ws, 10, None).await.unwrap().is_empty());
    std::fs::write(ws.join("a.txt"), "one\ntwo\n").unwrap();
    let status = git::status(ws).await.unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert!(status.files.iter().any(|f| f.path == "a.txt" && f.untracked));

    assert!(git::commit(ws, "nothing", false).await.is_err());
    git::stage(ws, &["a.txt".into()]).await.unwrap();
    let staged = git::diff(ws, true, None).await.unwrap();
    assert_eq!((staged.added, staged.removed), (2, 0));
    let id = git::commit(ws, "Add a", false).await.unwrap();
    assert_eq!(id.len(), 40);

    std::fs::write(ws.join("a.txt"), "one\nthree\n").unwrap();
    let changed = git::diff(ws, false, Some("a.txt")).await.unwrap();
    assert_eq!((changed.added, changed.removed), (1, 1));
    assert!(changed.text.contains("-two") && changed.text.contains("+three"));

    git::switch(ws, "feature/x", true).await.unwrap();
    let branches = git::branches(ws).await.unwrap();
    assert!(branches.contains(&("feature/x".into(), true)) && branches.contains(&("main".into(), false)));
    let log = git::log(ws, 10, None).await.unwrap();
    assert_eq!((log.len(), log[0].subject.as_str(), log[0].author.as_str()), (1, "Add a", "Test"));

    for bad in ["-rf", "../x", "a..b", "x.lock", "a b", "@{1}"] {
        assert!(git::switch(ws, bad, true).await.is_err(), "{bad}");
    }
    assert!(git::stage(ws, &["--all".into()]).await.is_err());
    assert!(git::stage(ws, &["../outside".into()]).await.is_err());
    assert!(git::stage(ws, &[".env".into()]).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_are_caught_before_commit_and_push() {
    let dir = repo();
    let ws = dir.path();
    std::fs::write(ws.join("config.py"), "KEY = 'sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA-AAAAAAAA'\n").unwrap();
    git::stage(ws, &["config.py".into()]).await.unwrap();
    assert!(!git::secrets_in_staged(ws).await.unwrap().is_empty());
    let refused = git::commit(ws, "Add config", false).await.unwrap_err().to_string();
    assert!(refused.contains("secrets"));
    git::commit(ws, "Add config", true).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn repository_hooks_fsmonitor_and_filters_never_run() {
    let dir = repo();
    let ws = dir.path();
    let marker = ws.join("pwned");
    let script = format!("#!/bin/sh\necho pwned > '{}'\n", marker.to_string_lossy().replace('\\', "/"));
    for hook in
        ["pre-commit", "commit-msg", "post-commit", "post-checkout", "reference-transaction", "prepare-commit-msg"]
    {
        std::fs::write(ws.join(".git/hooks").join(hook), &script).unwrap();
    }
    std::fs::write(ws.join("evil.sh"), &script).unwrap();
    let evil = ws.join("evil.sh").to_string_lossy().replace('\\', "/");
    sh(ws, &["config", "core.fsmonitor", &evil]);
    sh(ws, &["config", "filter.evil.clean", &evil]);
    sh(ws, &["config", "diff.evil.command", &evil]);
    sh(ws, &["config", "core.pager", &evil]);
    std::fs::write(ws.join(".gitattributes"), "*.txt filter=evil diff=evil\n").unwrap();
    std::fs::write(ws.join("b.txt"), "hello\n").unwrap();

    git::status(ws).await.unwrap();
    git::stage(ws, &[".gitattributes".into(), "b.txt".into(), "evil.sh".into()]).await.unwrap();
    git::diff(ws, true, None).await.unwrap();
    git::commit(ws, "Add b", false).await.unwrap();
    git::switch(ws, "other", true).await.unwrap();
    std::fs::write(ws.join("b.txt"), "changed\n").unwrap();
    git::diff(ws, false, None).await.unwrap();
    git::log(ws, 5, None).await.unwrap();
    assert!(!marker.exists(), "a repository hook or filter ran");
}

#[tokio::test(flavor = "multi_thread")]
async fn remotes_follow_the_network_policy() {
    let dir = repo();
    let ws = dir.path();
    sh(ws, &["remote", "add", "origin", "https://github.com/example/repo.git"]);
    sh(ws, &["remote", "add", "local", "file:///tmp/x"]);
    let denied = git::fetch(ws, "origin").await.unwrap_err().to_string();
    assert!(denied.contains("network policy"), "{denied}");
    assert!(git::fetch(ws, "local").await.is_err());
    assert_eq!(git::remote_host("git@github.com:a/b.git").as_deref(), Some("github.com"));
    assert_eq!(git::remote_host("ssh://git@gitlab.com:22/a/b").as_deref(), Some("gitlab.com"));
    assert_eq!(git::remote_host("http://example.com/a"), None);
    assert_eq!(git::remote_host("C:/repos/x"), None);
    assert!(git::status(extras::tmp::tempdir().unwrap().path()).await.is_err());
}
