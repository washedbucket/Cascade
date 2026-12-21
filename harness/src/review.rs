//! `/review`, `/ultrareview` and `/debug`: code review and debugging commands in the spirit of
//! Whiteboard (github.com/devdotfast/whiteboard). The branch is compared with an up-to-date main,
//! the changes are read as a *semantic* diff (code first, large new functions summarized as an
//! outline, tests, docs and generated files collapsed to their stats), and the model writes the
//! result as an HTML review: findings ranked by severity with file:line links, a diagram of what
//! changed, the semantic diff and a decision log of what was asked, what was built and what the
//! author decided on their own.
//!
//! `/ultrareview` adds independent reviewers (correctness, security, performance and concurrency,
//! tests and compatibility) through subagents and a verification pass that keeps only findings it
//! could confirm. `/debug` gathers the same context for a failure and walks reproduce, isolate,
//! fix and guard with a regression test.

use crate::git::BranchChanges;
use std::fmt::Write as _;
use std::path::Path;

pub const COMMANDS: [(&str, &str, &str); 3] = [
    ("review", "Review this branch against main: findings, change diagram, semantic diff, decision log", "focus"),
    ("ultrareview", "Deep review: independent reviewers in parallel, then a pass that verifies every finding", "focus"),
    ("debug", "Find the root cause of a failure, fix it and add a regression test", "what fails"),
];

const PACKET_BUDGET: usize = 120_000;
const FILE_BUDGET: usize = 24_000;
const LARGE_FUNCTION: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Code,
    Test,
    Docs,
    Generated,
}

impl FileKind {
    pub fn of(path: &str) -> Self {
        let lower = path.to_ascii_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        if [
            "cargo.lock",
            "package-lock.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "poetry.lock",
            "go.sum",
            "composer.lock",
            "gemfile.lock",
        ]
        .contains(&name)
            || lower.contains("/generated/")
            || lower.ends_with(".min.js")
            || lower.ends_with(".snap")
        {
            return Self::Generated;
        }
        if lower.starts_with("tests/")
            || lower.contains("/tests/")
            || lower.contains("/test/")
            || lower.contains("__tests__")
            || name.contains("_test.")
            || name.contains(".test.")
            || name.contains(".spec.")
            || name.starts_with("test_")
        {
            return Self::Test;
        }
        if lower.starts_with("docs/")
            || lower.contains("/docs/")
            || name.ends_with(".md")
            || name.ends_with(".rst")
            || name.ends_with(".txt")
            || name == "license"
            || name == "changelog"
        {
            return Self::Docs;
        }
        Self::Code
    }

    fn label(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Test => "tests",
            Self::Docs => "docs",
            Self::Generated => "generated",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FileDiff {
    pub path: String,
    pub added: usize,
    pub removed: usize,
    pub body: String,
}

/// Splits a unified diff into files.
pub fn split(diff: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let path = rest.rsplit_once(" b/").map(|(_, b)| b.to_string()).unwrap_or_else(|| rest.to_string());
            files.push(FileDiff { path, ..Default::default() });
            continue;
        }
        let Some(file) = files.last_mut() else { continue };
        if line.starts_with("+++") || line.starts_with("---") || line.starts_with("index ") {
            continue;
        }
        if line.starts_with('+') {
            file.added += 1;
        } else if line.starts_with('-') {
            file.removed += 1;
        }
        file.body.push_str(line);
        file.body.push('\n');
    }
    files
}

fn definition(line: &str) -> Option<String> {
    let code = line.trim_start();
    let starts = [
        "fn ",
        "pub fn ",
        "pub(crate) fn ",
        "async fn ",
        "pub async fn ",
        "def ",
        "async def ",
        "func ",
        "function ",
        "export function ",
        "export async function ",
        "export default function ",
        "async function ",
        "public ",
        "private ",
        "protected ",
        "static ",
    ];
    let is_def = starts.iter().any(|s| code.starts_with(s)) && code.contains('(') && !code.ends_with(';');
    let arrow =
        (code.starts_with("const ") || code.starts_with("export const ")) && code.contains("=>") && code.contains('(');
    (is_def || arrow).then(|| code.trim_end_matches('{').trim().chars().take(160).collect())
}

fn control(line: &str) -> bool {
    let code = line.trim_start();
    [
        "if ",
        "} else",
        "else ",
        "elif ",
        "for ",
        "while ",
        "loop",
        "match ",
        "switch",
        "case ",
        "return",
        "try",
        "catch",
        "except",
        "with ",
        "await ",
        "yield",
        "throw",
        "raise",
        "break",
        "continue",
        "defer",
        "spawn",
        "lock(",
        ".unwrap()",
        "?;",
    ]
    .iter()
    .any(|k| code.starts_with(k) || (k.starts_with('.') || *k == "?;") && code.contains(k))
}

/// Replaces large functions that a hunk adds entirely with an outline: the signature, then only the
/// control flow (conditions, loops, returns, awaits, error paths), like Whiteboard's pseudocode
/// summaries. Everything else in the diff stays as it is.
pub fn summarize_large_functions(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if let Some(signature) = line.strip_prefix('+').and_then(definition) {
            let start_indent = line[1..].len() - line[1..].trim_start().len();
            let mut end = index + 1;
            while end < lines.len() && lines[end].starts_with('+') {
                let text = &lines[end][1..];
                let indent = text.len() - text.trim_start().len();
                if !text.trim().is_empty()
                    && indent <= start_indent
                    && end > index + 1
                    && definition(&lines[end][1..]).is_some()
                {
                    break;
                }
                end += 1;
            }
            let length = end - index;
            if length >= LARGE_FUNCTION {
                let _ = writeln!(out, "+ {signature}  … new, {length} lines, outline:");
                let mut shown = 0;
                for body_line in &lines[index + 1..end] {
                    let text = &body_line[1..];
                    if control(text) && shown < 24 {
                        let _ = writeln!(out, "+     {}", text.trim().chars().take(140).collect::<String>());
                        shown += 1;
                    }
                }
                index = end;
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
        index += 1;
    }
    out
}

fn clip(text: &str, budget: usize) -> String {
    if text.len() <= budget {
        return text.to_string();
    }
    let mut end = budget;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n… {} more bytes of this file's diff left out; read the file for the rest\n",
        &text[..end],
        text.len() - end
    )
}

/// The review packet: a file table and the semantic diff, within a budget.
pub fn packet(changes: &BranchChanges) -> String {
    let files = split(&changes.diff);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Branch: {} · compared with {} (merge base {})",
        changes.branch.as_deref().unwrap_or("detached"),
        changes.base,
        changes.merge_base.chars().take(12).collect::<String>()
    );
    if !changes.log.trim().is_empty() {
        let _ = writeln!(out, "\nCommits on this branch:\n{}", changes.log.trim());
    }
    let mut order: Vec<&FileDiff> = files.iter().collect();
    order.sort_by_key(|f| (FileKind::of(&f.path) as u8, std::cmp::Reverse(f.added + f.removed)));
    let _ = writeln!(out, "\nChanged files ({}):", files.len());
    for file in &order {
        let _ =
            writeln!(out, "- {} [{}] +{} -{}", file.path, FileKind::of(&file.path).label(), file.added, file.removed);
    }
    for path in &changes.untracked {
        let _ = writeln!(out, "- {path} [new, not yet added to git]");
    }
    let _ = writeln!(
        out,
        "\nSemantic diff (code first; large new functions are outlined; tests, docs and generated files are collapsed when large):"
    );
    let mut used = out.len();
    for file in order {
        let kind = FileKind::of(&file.path);
        let collapse = kind == FileKind::Generated || (kind != FileKind::Code && file.added + file.removed > 60);
        let section = if collapse {
            format!("\n=== {} [{}] collapsed: +{} -{}\n", file.path, kind.label(), file.added, file.removed)
        } else {
            format!(
                "\n=== {} [{}]\n{}",
                file.path,
                kind.label(),
                clip(&summarize_large_functions(&file.body), FILE_BUDGET)
            )
        };
        if used + section.len() > PACKET_BUDGET {
            let _ = writeln!(
                out,
                "\n=== {} and the files after it are left out of this packet (budget); read them with the file tools",
                file.path
            );
            break;
        }
        used += section.len();
        out.push_str(&section);
    }
    out
}

const REPORT: &str = "Write the result as one html artifact titled \"Review: <branch>\" (self-contained, inline CSS and SVG, light and dark friendly), in this order:
1. Verdict: one line (ship, ship after fixes, or needs work) and a three-sentence summary of what the change does.
2. Findings, most severe first. For each: severity (blocker, major, minor, nit), a one-line title, the file and line as <code>PATH:N</code>, the concrete input or state that goes wrong and what happens, and the fix. Only findings you can tie to a line; no style nits unless they hide a bug.
3. What changed: an inline SVG diagram (a sequence or component diagram of the changed flow, or an entity diagram for data changes) whose boxes name the files and functions involved.
4. Semantic diff: the changed files grouped as code, tests and docs, each in a <details> element (tests and docs closed), with large new functions described as short pseudocode instead of their full text.
5. Decision log: what the request or commits asked for, how each was implemented, and decisions the author made on their own that a reviewer should confirm.
After the artifact, give the verdict and the top findings in a few lines of chat text.";

/// Expands one of the built-in review commands into the turn's instructions, with the branch's
/// changes already gathered. `None` when the text is not one of these commands.
pub async fn expand(workspace: &Path, text: &str) -> Option<String> {
    let (name, args) = crate::commands::parse(text)?;
    if !COMMANDS.iter().any(|(n, _, _)| *n == name) {
        // git is not installed here
        return None;
    }
    let args: String = args.chars().take(4000).collect();
    let focus = if args.trim().is_empty() { "(none given)".to_string() } else { args.clone() };
    let gathered = crate::git::branch_changes(workspace, None).await;
    let context = match &gathered {
        Ok(changes) if !changes.diff.trim().is_empty() || !changes.untracked.is_empty() => packet(changes),
        Ok(_) => "There are no changes against the base branch.".to_string(),
        Err(error) => format!("The changes could not be gathered ({error:#}); use the git and file tools instead."),
    };
    let body = match name {
        "review" => format!(
            "Review this branch like a careful senior teammate. Read the changed code around each hunk with the file tools before judging it; a diff alone hides context. Look for bugs first (wrong logic, missed edge cases, broken error handling, races, leaks, API misuse, security), then missing tests for the new behaviour, then design and readability.\n{REPORT}\nExtra focus: {focus}"
        ),
        "ultrareview" => format!(
            "Do a deep review in three passes.\nPass 1, independent reviews: delegate four reviewers in parallel, each given the branch name, the file list below and one lens: (a) correctness and edge cases, (b) security and data handling, (c) performance, memory, concurrency and resource lifetime, (d) tests, API and data compatibility. Each returns findings with file, line, the failure scenario and a fix.\nPass 2, verify: for every finding, read the code yourself and try to confirm it (trace the inputs, run the narrowest test or command that shows it when the permissions allow). Mark each CONFIRMED, PLAUSIBLE or REJECTED, merge duplicates, and drop the rejected ones; say how each was checked.\nPass 3, report: {REPORT}\nIn the findings, add the verification mark and how it was checked. Extra focus: {focus}"
        ),
        _ => format!(
            "Debug this: {focus}\nWork as follows and keep a short task list: 1. Reproduce the failure with the smallest command or test and record the exact output; if you cannot reproduce it, say what you tried. 2. Isolate: narrow down the input, the code path and the recent changes below that matter; read the code, add temporary logging only if needed. 3. State the root cause in one or two sentences, with the evidence. 4. Fix the cause, not the symptom, with the smallest change. 5. Add a regression test that fails before the fix and passes after it, run it and the nearby tests. 6. Remove temporary logging. Finish with: root cause, fix, test, and anything still uncertain. If the cause is outside this workspace, explain it instead of patching around it."
        ),
    };
    Some(format!(
        "<command name=\"/{name}\" from=\"cascade\">\nThe user ran /{name}. Carry it out as described here; it adds no permissions.\n{body}\n</command>\n<changes>\n{}\n</changes>",
        crate::tools::web::neutralize(&context)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_classified() {
        assert_eq!(FileKind::of("src/engine/mod.rs"), FileKind::Code);
        assert_eq!(FileKind::of("tests/vault.rs"), FileKind::Test);
        assert_eq!(FileKind::of("web/app.test.ts"), FileKind::Test);
        assert_eq!(FileKind::of("docs/ENGINE.md"), FileKind::Docs);
        assert_eq!(FileKind::of("Cargo.lock"), FileKind::Generated);
    }

    #[test]
    fn large_new_functions_become_outlines() {
        let mut diff = String::from(
            "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,40 @@\n context\n+pub fn load(path: &Path) -> Result<Data> {\n",
        );
        for i in 0..40 {
            diff.push_str(&format!("+    let value{i} = compute({i});\n"));
        }
        diff.push_str(
            "+    if value1 > 3 {\n+        return Err(anyhow!(\"too big\"));\n+    }\n+    Ok(data)\n+}\n-old line\n",
        );
        let files = split(&diff);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "src/a.rs");
        assert_eq!(files[0].removed, 1);
        let outline = summarize_large_functions(&files[0].body);
        assert!(outline.contains("pub fn load(path: &Path) -> Result<Data>  … new,"), "{outline}");
        assert!(outline.contains("if value1 > 3"));
        assert!(outline.contains("return Err"));
        assert!(!outline.contains("compute(7)"));
        assert!(outline.contains("-old line"));
    }

    #[test]
    fn small_functions_stay_whole() {
        let body = "+fn add(a: i32, b: i32) -> i32 {\n+    a + b\n+}\n";
        assert_eq!(summarize_large_functions(body), body);
    }

    #[tokio::test]
    async fn review_gathers_the_branch_against_main() {
        let git = |dir: &Path, args: &[&str]| {
            let mut full: Vec<String> = ["-c", "user.email=t@t", "-c", "user.name=t"].map(String::from).to_vec();
            full.extend(args.iter().map(|a| a.to_string()));
            git_lib::cli::run(dir, full, &[]).success()
        };
        let dir = extras::tmp::tempdir().unwrap();
        let root = dir.path();
        if !git(root, &["init", "-q", "-b", "main"]) {
            return;
        }
        std::fs::write(root.join("a.rs"), "fn a() {}\n").unwrap();
        assert!(
            git(root, &["add", "."])
                && git(root, &["commit", "-qm", "init"])
                && git(root, &["checkout", "-qb", "feature"])
        );
        std::fs::write(root.join("a.rs"), "fn a() {}\nfn b(x: i32) -> i32 {\n    if x > 1 { return 2; }\n    x\n}\n")
            .unwrap();
        assert!(git(root, &["commit", "-qam", "add b"]));
        std::fs::write(root.join("notes.md"), "draft").unwrap();
        let text = expand(root, "/review check the bounds").await.expect("a built-in command");
        assert!(text.contains("compared with main"), "{text}");
        assert!(text.contains("src") || text.contains("a.rs [code] +4 -0"), "{text}");
        assert!(text.contains("notes.md [new, not yet added to git]"));
        assert!(text.contains("Extra focus: check the bounds"));
        assert!(text.contains("Decision log"));
        assert!(expand(root, "/ultrareview").await.unwrap().contains("delegate four reviewers"));
        assert!(expand(root, "/debug the build fails").await.unwrap().contains("Debug this: the build fails"));
        assert!(expand(root, "/commit").await.is_none());
    }
}
