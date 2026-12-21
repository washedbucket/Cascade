//! IDE-style diagnostics: finds the project's own checker (cargo check, tsc, ruff, go vet, mypy), runs it through the
//! command sandbox and turns its output into one `path:line:col severity message` list, so the assistant sees every
//! problem at once, the way an editor's problems panel does.

use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub path: String,
    pub line: usize,
    pub column: usize,
    pub severity: String,
    pub message: String,
}

/// The checker for the project at `workspace`, by the files it keeps at its root.
pub fn checker(workspace: &Path) -> Option<Vec<String>> {
    let has = |name: &str| workspace.join(name).is_file();
    let argv: &[&str] = if has("Cargo.toml") {
        &["cargo", "check", "--all-targets", "--message-format=short"]
    } else if has("tsconfig.json") {
        &["npx", "--no-install", "tsc", "--noEmit", "--pretty", "false"]
    } else if has("go.mod") {
        &["go", "vet", "./..."]
    } else if has("pyproject.toml") || has("setup.py") || has("requirements.txt") {
        if which("ruff") {
            &["ruff", "check", "--output-format=concise", "."]
        } else {
            &["python3", "-m", "mypy", "--no-error-summary", "--show-column-numbers", "."]
        }
    } else {
        return None;
    };
    Some(argv.iter().map(|s| s.to_string()).collect())
}

fn which(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|p| p.join(program).is_file()))
}

fn severity_of(text: &str) -> (&'static str, &str) {
    let t = text.trim_start();
    for (word, name) in [("error", "error"), ("warning", "warning"), ("note", "note"), ("help", "note")] {
        if let Some(rest) = t.strip_prefix(word).filter(|r| r.starts_with([':', '[', ' '])) {
            // "error[E0425]: msg", "error TS2304: msg", "error: msg"
            let rest = rest.trim_start_matches(|c: char| c != ':').trim_start_matches(':').trim();
            return (name, rest);
        }
    }
    ("error", t)
}

/// Parses `path:line:col: message` (rustc short, ruff, go vet, mypy, eslint unix) and `path(line,col): message` (tsc).
pub fn parse(output: &str) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for line in output.lines() {
        let line = line.trim_end();
        if let Some((head, rest)) = line.split_once("): ")
            && let Some((path, at)) = head.rsplit_once('(')
            && let Some((l, c)) = at.split_once(',')
            && let (Ok(l), Ok(c)) = (l.trim().parse::<usize>(), c.trim().parse::<usize>())
            && !path.contains(' ')
        {
            let (severity, message) = severity_of(rest);
            out.push(Diagnostic {
                path: path.trim_start_matches("./").to_string(),
                line: l,
                column: c,
                severity: severity.into(),
                message: message.chars().take(400).collect(),
            });
            continue;
        }
        let mut parts = line.splitn(4, ':');
        let (Some(path), Some(l), Some(third)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(l) = l.trim().parse::<usize>() else { continue };
        if path.is_empty() || path.contains(' ') || path.starts_with("http") {
            continue;
        }
        let (column, rest) = match third.trim().parse::<usize>() {
            Ok(c) => (c, parts.next().unwrap_or("").to_string()),
            Err(_) => (0, format!("{third}{}", parts.next().map(|r| format!(":{r}")).unwrap_or_default())),
        };
        let (severity, message) = severity_of(&rest);
        if message.is_empty() {
            continue;
        }
        out.push(Diagnostic {
            path: path.trim_start_matches("./").to_string(),
            line: l,
            column,
            severity: severity.into(),
            message: message.chars().take(400).collect(),
        });
    }
    out.dedup();
    out
}

pub fn render(argv: &[String], output: &str, found: &[Diagnostic]) -> String {
    if found.is_empty() {
        let tail: String =
            output.lines().rev().take(30).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
        return format!("{} reported no problems it could place on a line.\n{tail}", argv.join(" "));
    }
    let errors = found.iter().filter(|d| d.severity == "error").count();
    let warnings = found.iter().filter(|d| d.severity == "warning").count();
    let mut text = format!("{}: {errors} errors, {warnings} warnings\n", argv.join(" "));
    for d in found.iter().take(200) {
        text.push_str(&format!("{}:{}:{} {} {}\n", d.path, d.line, d.column, d.severity, d.message));
    }
    if found.len() > 200 {
        text.push_str(&format!("… {} more\n", found.len() - 200));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_common_checker_formats() {
        let out = "src/main.rs:10:5: error[E0425]: cannot find value `x` in this scope\nsrc/lib.rs:3:1: warning: unused import: `std::io`\nsrc/app.ts(12,7): error TS2304: Cannot find name 'foo'.\n./pkg/a.go:4:2: printf call has arguments but no formatting directives\napp.py:1:8: F401 [*] `os` imported but unused\n   Compiling cascade v1.0\nerror: could not compile `cascade`\n";
        let found = parse(out);
        assert_eq!(found.len(), 5, "{found:?}");
        assert_eq!(
            found[0],
            Diagnostic {
                path: "src/main.rs".into(),
                line: 10,
                column: 5,
                severity: "error".into(),
                message: "cannot find value `x` in this scope".into()
            }
        );
        assert_eq!(found[1].severity, "warning");
        assert_eq!((found[2].path.as_str(), found[2].line, found[2].column), ("src/app.ts", 12, 7));
        assert_eq!(found[2].message, "Cannot find name 'foo'.");
        assert_eq!(found[3].path, "pkg/a.go");
        assert_eq!(found[4].message, "F401 [*] `os` imported but unused");
    }
}
