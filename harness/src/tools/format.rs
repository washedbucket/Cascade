//! Formatters run after the assistant writes a file. `.cascade/config.toml` maps a file extension to a formatter name
//! (`[formatters]`, `rs = "rustfmt"`); only the built-in commands below are ever run, so a workspace file cannot name a
//! program to execute. Current limit: fixed list of formatters, add a row here when a project needs another one.

use std::path::Path;

/// Formatter name, the command before the file path, and the extensions it handles.
const BUILTIN: &[(&str, &[&str], &[&str])] = &[
    ("rustfmt", &["rustfmt"], &["rs"]),
    (
        "prettier",
        &["prettier", "--write"],
        &["js", "jsx", "ts", "tsx", "css", "scss", "html", "json", "md", "yaml", "yml"],
    ),
    ("black", &["black", "-q"], &["py"]),
    ("ruff", &["ruff", "format"], &["py"]),
    ("gofmt", &["gofmt", "-w"], &["go"]),
    ("clang-format", &["clang-format", "-i"], &["c", "h", "cc", "cpp", "hpp", "cxx"]),
];

/// The command that formats `path` (relative to the workspace), or None when no formatter is set for its extension.
pub fn argv_for(workspace: &Path, path: &str) -> Option<Vec<String>> {
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    let config = crate::config::load(workspace).ok()?;
    let name = config
        .formatters
        .iter()
        .find(|(ext, _)| ext.trim_start_matches('.').eq_ignore_ascii_case(&extension))
        .map(|(_, name)| name.as_str())?;
    let (_, command, _) = BUILTIN.iter().find(|(id, _, exts)| *id == name && exts.contains(&extension.as_str()))?;
    Some(command.iter().map(|part| part.to_string()).chain(std::iter::once(path.to_string())).collect())
}
