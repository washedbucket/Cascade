//! How risky a tool call is: reads, changes, network use and destructive commands, which decides whether it runs or
//! asks.

use std::path::Path;

const ELEVATION: &[&str] = &["sudo", "su", "doas", "pkexec", "runas", "gsudo", "sudo-rs"];
const SYSTEM: &[&str] = &[
    "fdisk", "sfdisk", "gdisk", "parted", "diskpart", "format", "wipefs", "shutdown", "reboot", "halt", "poweroff",
    "init", "telinit", "bcdedit", "bootrec", "bootsect", "vssadmin", "wbadmin", "mount", "umount", "swapoff", "insmod",
    "rmmod", "modprobe", "sysctl", "csrutil", "nvram",
];
const DELETES: &[&str] = &["rm", "rmdir", "del", "rd", "erase", "unlink", "shred", "srm", "trash", "trash-put"];
const PERMISSIONS: &[&str] = &["chmod", "chown", "chgrp", "icacls", "cacls", "attrib", "takeown", "setfacl", "chattr"];
const PROCESS: &[&str] = &[
    "kill",
    "pkill",
    "killall",
    "taskkill",
    "tskill",
    "schtasks",
    "crontab",
    "setx",
    "systemctl",
    "launchctl",
    "service",
    "at",
];
const INSTALLERS: &[&str] = &[
    "winget",
    "choco",
    "scoop",
    "apt",
    "apt-get",
    "dnf",
    "yum",
    "zypper",
    "pacman",
    "apk",
    "brew",
    "port",
    "snap",
    "flatpak",
    "nix-env",
    "gem",
    "sdkmanager",
];
const CLOUD: &[&str] = &[
    "kubectl",
    "helm",
    "terraform",
    "pulumi",
    "aws",
    "gcloud",
    "az",
    "heroku",
    "vercel",
    "netlify",
    "flyctl",
    "fly",
    "firebase",
    "wrangler",
    "doctl",
    "gh",
    "glab",
    "twine",
];
const NETWORK: &[&str] = &[
    "curl",
    "wget",
    "ssh",
    "scp",
    "sftp",
    "rsync",
    "ftp",
    "nc",
    "ncat",
    "netcat",
    "telnet",
    "socat",
    "certutil",
    "bitsadmin",
];
const ROOTS: &[&str] = &[
    "/",
    "/*",
    "~",
    "~/",
    "~/*",
    "$home",
    "${home}",
    "%userprofile%",
    "%systemroot%",
    "%windir%",
    "c:",
    "c:\\",
    "c:/",
    "c:\\*",
    "\\",
    "/.",
    ".",
];

pub enum Risk {
    Forbidden(String),
    Risky(String),
    Routine,
}

fn program(argv: &[String]) -> String {
    let name = Path::new(&argv[0]).file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(stripped) = name.strip_suffix(suffix) {
            return stripped.to_string();
        }
    }
    name
}

fn has(args: &[String], wanted: &[&str]) -> bool {
    args.iter().any(|a| wanted.iter().any(|w| a.eq_ignore_ascii_case(w)))
}

fn flag(args: &[String], short: char, long: &[&str]) -> bool {
    args.iter().any(|a| {
        let lower = a.to_ascii_lowercase();
        long.contains(&lower.as_str())
            || (lower.starts_with('-') && !lower.starts_with("--") && lower[1..].contains(short))
    })
}

fn outside(arg: &str, workspace: &Path) -> bool {
    let lower = arg.to_ascii_lowercase();
    if lower.starts_with('~')
        || lower.contains("$home")
        || lower.contains("%userprofile%")
        || lower.contains("%appdata%")
        || lower.contains("%localappdata%")
    {
        return true;
    }
    let value = arg.split_once('=').map(|(_, v)| v).unwrap_or(arg);
    let path = Path::new(value);
    if !(path.is_absolute() || value.starts_with('\\') || value.len() >= 2 && value.as_bytes()[1] == b':') {
        return value.split(['/', '\\']).filter(|part| *part == "..").count() > 0
            && crate::tools::workspace_path(workspace, value).is_err();
    }
    let base = std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    !resolved.starts_with(&base)
}

fn root_target(args: &[String]) -> bool {
    args.iter().filter(|a| !a.starts_with('-') && !(a.starts_with('/') && a.len() > 1 && a.len() <= 3)).any(|a| {
        let lower = a.trim_end_matches(['/', '\\']).to_ascii_lowercase();
        ROOTS.contains(&a.to_ascii_lowercase().as_str())
            || ROOTS.contains(&lower.as_str())
            || lower.is_empty()
            || (lower.len() == 2 && lower.ends_with(':'))
    })
}

/// Whether a git setting (as `key` or `key=value`) makes git run a program when it is used later.
fn git_runs_program(argument: &str) -> bool {
    let key = argument.split('=').next().unwrap_or("").to_ascii_lowercase();
    [
        "core.hookspath",
        "core.fsmonitor",
        "core.sshcommand",
        "core.pager",
        "core.editor",
        "core.askpass",
        "sequence.editor",
        "gpg.program",
        "gpg.ssh.program",
        "credential.helper",
        "diff.external",
        "uploadpack.packobjectshook",
    ]
    .contains(&key.as_str())
        || key.starts_with("alias.")
        || key.starts_with("filter.")
        || key.starts_with("credential.") && key.ends_with(".helper")
        || key.ends_with(".textconv")
        || key.ends_with(".command")
            && (key.starts_with("diff.")
                || key.starts_with("merge.")
                || key.starts_with("difftool.")
                || key.starts_with("mergetool."))
        || key.ends_with(".cmd") && (key.starts_with("difftool.") || key.starts_with("mergetool."))
}

/// Whether a sed script runs commands (the `e` command or the `e` flag of `s`) or writes files (`w`, `W`, the `w`
/// flag). The scripts are the values of `-e`/`--expression`, else the first argument that is not an option.
fn sed_runs_or_writes(args: &[String]) -> bool {
    let mut scripts: Vec<&str> = Vec::new();
    let mut take_next = false;
    for a in args {
        if take_next {
            scripts.push(a);
            take_next = false;
        } else if a == "-e" || a == "--expression" {
            take_next = true;
        } else if let Some(v) = a.strip_prefix("--expression=") {
            scripts.push(v);
        } else if a == "-f" || a.starts_with("--file") {
            // A script file cannot be checked here.
            return true;
        }
    }
    if scripts.is_empty()
        && let Some(first) = args.iter().find(|a| !a.starts_with('-'))
    {
        scripts.push(first);
    }
    scripts.iter().flat_map(|s| s.split([';', '\n'])).any(|command| {
        let command = command
            .trim_start_matches(|c: char| c.is_whitespace() || c.is_ascii_digit() || c == '$' || c == ',' || c == '!');
        let mut chars = command.chars();
        match chars.next() {
            Some('e') | Some('w') | Some('W') => chars.next().is_none_or(char::is_whitespace),
            Some('s') => match chars.next() {
                Some(delimiter) if !delimiter.is_alphanumeric() && !delimiter.is_whitespace() => {
                    let flags = command.rsplit(delimiter).next().unwrap_or("");
                    command.matches(delimiter).count() >= 3 && (flags.contains('e') || flags.contains('w'))
                }
                _ => false,
            },
            _ => false,
        }
    })
}

pub fn assess(argv: &[String], workspace: &Path, network: bool) -> Risk {
    if argv.is_empty() {
        return Risk::Forbidden("the command is empty".into());
    }
    let name = program(argv);
    let args = &argv[1..];
    if ELEVATION.contains(&name.as_str()) {
        return Risk::Forbidden(format!("{name} raises privileges, which Cascade never does"));
    }
    if SYSTEM.contains(&name.as_str()) || name.starts_with("mkfs") {
        return Risk::Forbidden(format!("{name} changes disks, boot or system state"));
    }
    if args.iter().any(|a| a.eq_ignore_ascii_case("--no-preserve-root")) {
        return Risk::Forbidden("--no-preserve-root is never allowed".into());
    }
    if name == "dd" && args.iter().any(|a| a.to_ascii_lowercase().starts_with("of=/dev") || a.starts_with("of=\\\\.\\"))
    {
        return Risk::Forbidden("dd onto a device is never allowed".into());
    }
    if name == "cipher" && args.iter().any(|a| a.to_ascii_lowercase().starts_with("/w")) {
        return Risk::Forbidden("cipher /w wipes free disk space".into());
    }
    if name == "reg" && has(args, &["delete", "add", "import", "restore", "load", "unload", "copy"]) {
        return Risk::Forbidden("changing the Windows registry is never allowed".into());
    }
    if name == "sc" && has(args, &["delete", "stop", "config", "create", "failure", "sdset"]) {
        return Risk::Forbidden("changing Windows services is never allowed".into());
    }
    if name == "netsh" && has(args, &["advfirewall", "firewall", "reset", "set", "delete", "add"]) {
        return Risk::Forbidden("changing network or firewall settings is never allowed".into());
    }
    if (DELETES.contains(&name.as_str()) || PERMISSIONS.contains(&name.as_str())) && root_target(args) {
        return Risk::Forbidden(format!("{name} on a drive, home or root folder is never allowed"));
    }
    if DELETES.contains(&name.as_str()) && args.iter().any(|a| !a.starts_with('-') && outside(a, workspace)) {
        return Risk::Forbidden(format!("{name} outside the workspace is never allowed"));
    }
    if name == "git" && has(args, &["--git-dir", "--work-tree"]) && args.iter().any(|a| outside(a, workspace)) {
        return Risk::Forbidden("git on a repository outside the workspace is never allowed".into());
    }
    if network {
        return Risk::Risky("the command asks for network access".into());
    }
    if DELETES.contains(&name.as_str()) {
        return Risk::Risky(format!(
            "{name} deletes files{}",
            if flag(args, 'r', &["--recursive"]) { " recursively" } else { "" }
        ));
    }
    if PERMISSIONS.contains(&name.as_str()) {
        return Risk::Risky(format!("{name} changes file permissions"));
    }
    if PROCESS.contains(&name.as_str()) {
        return Risk::Risky(format!("{name} controls processes or scheduled tasks"));
    }
    if INSTALLERS.contains(&name.as_str()) || CLOUD.contains(&name.as_str()) || NETWORK.contains(&name.as_str()) {
        return Risk::Risky(format!("{name} installs software, reaches remote services or changes cloud resources"));
    }
    let sub = args.iter().find(|a| !a.starts_with('-')).map(|a| a.to_ascii_lowercase()).unwrap_or_default();
    let risky_sub = match name.as_str() {
        "git" => {
            (match sub.as_str() {
                "push" | "clean" | "rebase" | "filter-branch" | "filter-repo" | "update-ref" | "reflog" | "gc"
                | "prune" | "replace" | "worktree" => true,
                "reset" => has(args, &["--hard", "--merge", "--keep"]),
                "checkout" | "restore" => {
                    has(args, &["--", ".", "--force", "-f", "--staged"]) || args.iter().any(|a| a == ".")
                }
                "branch" | "tag" => has(args, &["-d", "-D", "--delete", "-f", "--force"]),
                "stash" => has(args, &["drop", "clear"]),
                "remote" => has(args, &["remove", "rm", "set-url", "rename"]),
                // Settings that make git run a program later (hooks, a file-system monitor, an SSH command, a pager,
                // an editor, credential helpers, filters, aliases) are as risky as running it now.
                "config" => has(args, &["--global", "--system"]) || args.iter().any(|a| git_runs_program(a)),
                _ => false,
            }) || (args.iter().any(|a| a == "-c" || a.starts_with("--config-env"))
                && args.iter().any(|a| git_runs_program(a)))
        }
        // find can run programs and delete files on everything it walks.
        "find" => has(args, &["-exec", "-execdir", "-ok", "-okdir", "-delete", "-fprint", "-fprintf", "-fls"]),
        // GNU sed's `e` flag and command run the pattern space as a shell command; `w` writes anywhere.
        "sed" => sed_runs_or_writes(args),
        "cargo" if matches!(sub.as_str(), "run" | "xtask") => true,
        "npx" | "pnpx" | "bunx" => true,
        "npm" | "pnpm" | "yarn" | "bun" => {
            matches!(
                sub.as_str(),
                "publish" | "unpublish" | "deprecate" | "owner" | "login" | "logout" | "adduser" | "token" | "link"
            ) || has(args, &["-g", "--global"])
                || sub == "global"
        }
        "cargo" => matches!(sub.as_str(), "publish" | "yank" | "owner" | "login" | "logout" | "install" | "uninstall"),
        "pip" | "pip3" | "uv" | "pipx" | "poetry" => {
            matches!(sub.as_str(), "install" | "uninstall" | "publish" | "upload")
        }
        "go" => matches!(sub.as_str(), "install" | "clean") && (sub != "clean" || has(args, &["-modcache", "-cache"])),
        "dotnet" => sub == "tool" || sub == "nuget" || has(args, &["-g", "--global"]),
        "rustup" => {
            matches!(sub.as_str(), "toolchain" | "default" | "self" | "update" | "uninstall" | "component" | "target")
        }
        "docker" | "podman" => {
            !matches!(sub.as_str(), "ps" | "images" | "version" | "info" | "logs" | "inspect" | "build")
        }
        "mv" | "move" | "cp" | "copy" | "xcopy" | "robocopy" | "ln" | "mklink" => {
            args.iter().any(|a| !a.starts_with('-') && outside(a, workspace))
        }
        _ => false,
    };
    if risky_sub {
        return Risk::Risky(format!("{name} {sub} can change history, publish, install or remove things"));
    }
    if args.iter().any(|a| !a.starts_with('-') && outside(a, workspace)) {
        return Risk::Risky("it names a file or folder outside the workspace".into());
    }
    if args.iter().any(|a| crate::security::guard::sensitive_path(Path::new(a)).is_some()) {
        return Risk::Risky("it names a protected file such as keys or environment secrets".into());
    }
    Risk::Routine
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| p.to_string()).collect()
    }

    fn check(parts: &[&str]) -> &'static str {
        match assess(&argv(parts), Path::new("."), false) {
            Risk::Forbidden(_) => "forbidden",
            Risk::Risky(_) => "risky",
            Risk::Routine => "routine",
        }
    }

    #[test]
    fn catastrophic_commands_are_forbidden_everywhere() {
        assert_eq!(check(&["sudo", "ls"]), "forbidden");
        assert_eq!(check(&["rm", "-rf", "/"]), "forbidden");
        assert_eq!(check(&["rm", "-rf", "--no-preserve-root", "x"]), "forbidden");
        assert_eq!(check(&["rm", "-rf", "~"]), "forbidden");
        assert_eq!(check(&["rmdir", "/s", "/q", "C:\\"]), "forbidden");
        assert_eq!(check(&["mkfs.ext4", "/dev/sda1"]), "forbidden");
        assert_eq!(check(&["reg", "delete", "HKLM\\Software\\X"]), "forbidden");
        assert_eq!(check(&["diskpart"]), "forbidden");
    }

    #[test]
    fn risky_and_routine_commands_are_told_apart() {
        assert_eq!(check(&["rm", "-rf", "target"]), "risky");
        assert_eq!(check(&["git", "push", "--force"]), "risky");
        assert_eq!(check(&["git", "reset", "--hard"]), "risky");
        assert_eq!(check(&["npm", "install", "-g", "x"]), "risky");
        assert_eq!(check(&["winget", "install", "x"]), "risky");
        assert_eq!(check(&["cargo", "test"]), "routine");
        assert_eq!(check(&["cargo", "clippy", "--all-targets"]), "routine");
        assert_eq!(check(&["npm", "test"]), "routine");
        assert_eq!(check(&["git", "status"]), "routine");
        assert_eq!(check(&["git", "commit", "-m", "x"]), "routine");
    }
}
