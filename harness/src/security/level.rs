//! How strongly the assistant's commands are held, picked in settings:
//!
//! - **High** isolates every command with the operating system: bubblewrap or, without it, Landlock and fresh
//!   namespaces on Linux, Seatbelt on macOS, and a low-integrity restricted token in a job object on Windows. The
//!   command sees the workspace and its own home, nothing else of yours, and no network unless allowed.
//! - **Low** checks each command in software before it runs (programs, arguments and the code given to script
//!   interpreters), strips secrets from its environment and caps its resources, then runs it as you. It starts
//!   faster and works where the operating system offers no sandbox.
//!
//! Both levels keep the never-allowed commands of `tools::risk`, the network rules and the permission mode.

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    High,
    Low,
}

impl Level {
    pub fn of(workspace: &Path) -> Self {
        crate::config::load(workspace).map(|c| c.sandbox).unwrap_or_default()
    }
}

/// What High uses on this computer, or why it cannot run here.
pub fn high_backend() -> std::result::Result<&'static str, String> {
    if cfg!(windows) {
        return Ok("restricted token and job object");
    }
    if cfg!(target_os = "macos") {
        return Ok("Seatbelt");
    }
    if cfg!(target_os = "linux") {
        if super::Sandbox::backend() == super::SandboxBackend::Bwrap {
            return Ok("bubblewrap");
        }
        #[cfg(target_os = "linux")]
        if native::landlock_abi() > 0 {
            return Ok("Landlock");
        }
        return Err("this kernel has neither bubblewrap nor Landlock; pick Low or install bubblewrap".into());
    }
    Err("this system has no operating-system sandbox Cascade can use; pick Low".into())
}

/// Commands Low refuses outright: they delete, change permissions or privileges, reach the network or other
/// processes, or run text as code where the checks cannot see it.
const LOW_BLOCKED: &[&str] = &[
    "rm",
    "rmdir",
    "del",
    "rd",
    "erase",
    "shred",
    "dd",
    "mkfs",
    "fdisk",
    "mount",
    "umount",
    "chmod",
    "chown",
    "chgrp",
    "icacls",
    "takeown",
    "sudo",
    "su",
    "doas",
    "pkexec",
    "runas",
    "passwd",
    "kill",
    "killall",
    "pkill",
    "taskkill",
    "shutdown",
    "reboot",
    "halt",
    "poweroff",
    "eval",
    "source",
    "exec",
    "powershell",
    "pwsh",
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "cmd",
];
const LOW_NETWORK: &[&str] =
    &["curl", "wget", "nc", "ncat", "netcat", "socat", "ssh", "scp", "sftp", "rsync", "ftp", "telnet"];
const INTERPRETERS: &[&str] = &["python", "python3", "py", "node", "deno", "bun", "ruby", "perl", "php"];

/// Code patterns Low refuses in scripts it can read: shell escapes, raw sockets and HTTP clients (unless the
/// network is allowed), system secrets and tampering with signals or timeouts.
const CODE_ESCAPES: &[&str] = &[
    "os.system",
    "subprocess",
    "os.popen",
    "os.exec",
    "os.spawn",
    "pty.spawn",
    "child_process",
    "ctypes",
    "__import__(",
    "importlib",
    "execSync",
    "spawnSync",
    "`",
    "system(",
];
const CODE_NETWORK: &[&str] = &[
    "requests",
    "urllib",
    "http.client",
    "socket",
    "httpx",
    "aiohttp",
    "fetch(",
    "net.connect",
    "require('http",
    "require(\"http",
];
const CODE_SECRETS: &[&str] = &[
    "/etc/passwd",
    "/etc/shadow",
    ".ssh/",
    ".aws/",
    ".config/gcloud",
    "id_rsa",
    ".netrc",
    "signal.signal",
    "signal.alarm",
    "setrlimit",
    "resource.setrlimit",
];

fn program(argv: &[String]) -> String {
    let name = Path::new(&argv[0]).file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    [".exe", ".cmd", ".bat", ".com"].iter().find_map(|s| name.strip_suffix(s)).map(str::to_string).unwrap_or(name)
}

fn code_problem(code: &str, network: bool) -> Option<String> {
    let lower = code.to_ascii_lowercase();
    let found = |list: &[&str]| list.iter().find(|p| lower.contains(&p.to_ascii_lowercase())).map(|p| p.to_string());
    if let Some(p) = found(CODE_ESCAPES) {
        return Some(format!("the code uses {p}, which runs other programs"));
    }
    if !network && let Some(p) = found(CODE_NETWORK) {
        return Some(format!("the code uses {p} while the network is off"));
    }
    found(CODE_SECRETS).map(|p| format!("the code touches {p}"))
}

/// The software checks of Low, on top of `tools::risk`.
pub fn screen(argv: &[String], workspace: &Path, network: bool) -> Result<()> {
    let Some(first) = argv.first() else { bail!("the command is empty") };
    let _ = first;
    let name = program(argv);
    let base = name.as_str();
    if LOW_BLOCKED.contains(&base) {
        bail!("{base} is not allowed in the Low sandbox; use the file tools, or switch to High in settings");
    }
    if !network && LOW_NETWORK.contains(&base) {
        bail!("{base} reaches the network, which is off for this command");
    }
    // Low runs as the user, so it cannot hide Cascade's own state; it refuses commands that name it instead.
    if let Some(bad) = argv[1..].iter().find(|a| !a.starts_with('-') && super::names_protected(workspace, a)) {
        bail!("{bad} is part of Cascade's own settings and data, which commands may not touch");
    }
    let interpreter = INTERPRETERS.iter().any(|i| {
        base == *i || (base.starts_with(i) && base[i.len()..].chars().all(|c| c.is_ascii_digit() || c == '.'))
    });
    if interpreter {
        let args = &argv[1..];
        let inline = args
            .iter()
            .position(|a| a == "-c" || a == "-e" || a == "--eval" || a == "-p")
            .and_then(|i| args.get(i + 1));
        let code = match inline {
            Some(code) => Some(code.clone()),
            None => args.iter().find(|a| !a.starts_with('-')).and_then(|script| {
                let path = crate::tools::workspace_path(workspace, script).ok()?;
                (std::fs::metadata(&path).ok()?.len() <= 2 << 20).then(|| std::fs::read_to_string(path).ok()).flatten()
            }),
        };
        if args.iter().any(|a| a == "-m") && args.iter().any(|a| a == "pip" || a == "ensurepip") && !network {
            bail!("installing packages needs the network");
        }
        if let Some(code) = code
            && let Some(problem) = code_problem(&code, network)
        {
            bail!("refused by the Low sandbox: {problem}");
        }
    }
    Ok(())
}

/// Environment variables that look like secrets; Low never passes them on.
pub fn secret(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL", "AUTH", "COOKIE", "SESSION", "PRIVATE"]
        .iter()
        .any(|w| upper.contains(w))
}

/// Resource caps of Low: 100 MB per file written, 8 GB of memory, 600 s of processor time, no core dumps.
pub const FILE_LIMIT: u64 = 100 << 20;
pub const MEMORY_LIMIT: u64 = 8 << 30;
pub const CPU_SECONDS: u64 = 600;

/// A Low command on Linux or macOS: the checked program, run as you with a clean environment and resource caps.
#[cfg(unix)]
pub fn low_command(
    workspace: &Path,
    argv: &[String],
    home: &Path,
    extra: &[(String, String)],
) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(&argv[0]);
    command.args(&argv[1..]).current_dir(workspace).env_clear();
    for (k, v) in std::env::vars() {
        if matches!(k.as_str(), "PATH" | "LANG" | "LC_ALL" | "TERM" | "TZ" | "USER" | "LOGNAME" | "SHELL" | "TMPDIR")
            && !secret(&k)
        {
            command.env(k, v);
        }
    }
    command.env("HOME", home).envs(extra.iter().cloned());
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    unsafe {
        command.pre_exec(|| {
            let cap = |resource, value: u64| {
                let limit = libc::rlimit { rlim_cur: value as libc::rlim_t, rlim_max: value as libc::rlim_t };
                libc::setrlimit(resource, &limit);
            };
            cap(libc::RLIMIT_FSIZE, FILE_LIMIT);
            cap(libc::RLIMIT_CPU, CPU_SECONDS);
            cap(libc::RLIMIT_CORE, 0);
            #[cfg(target_os = "linux")]
            cap(libc::RLIMIT_AS, MEMORY_LIMIT);
            libc::setsid();
            Ok(())
        });
    }
    command
}

/// High without bubblewrap on Linux, and High on macOS, with the kernel's own sandbox and no helper program.
#[cfg(unix)]
pub mod native {
    use anyhow::{Context, Result, bail};
    use std::path::Path;

    /// Landlock's ABI version on this kernel (0 when it is missing or turned off).
    #[cfg(target_os = "linux")]
    pub fn landlock_abi() -> i64 {
        const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1;
        unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<u8>(),
                0usize,
                LANDLOCK_CREATE_RULESET_VERSION,
            )
        }
        .max(0) as i64
    }

    #[cfg(target_os = "linux")]
    mod landlock {
        pub const READ_FILE: u64 = 1 << 2;
        pub const READ_DIR: u64 = 1 << 3;
        pub const EXECUTE: u64 = 1 << 0;
        /// Every filesystem right of ABI 1 to 5 (execute .. ioctl_dev).
        pub fn all_fs(abi: i64) -> u64 {
            // ABI 1: execute .. make_sym
            let mut rights = (1u64 << 13) - 1;
            if abi >= 2 {
                // refer
                rights |= 1 << 13;
            }
            if abi >= 3 {
                // truncate
                rights |= 1 << 14;
            }
            if abi >= 5 {
                // ioctl_dev
                rights |= 1 << 15;
            }
            rights
        }
        pub const NET_BIND: u64 = 1 << 0;
        pub const NET_CONNECT: u64 = 1 << 1;
        #[repr(C)]
        pub struct RulesetAttr {
            pub handled_access_fs: u64,
            pub handled_access_net: u64,
        }
        #[repr(C, packed)]
        pub struct PathBeneath {
            pub allowed_access: u64,
            pub parent_fd: i32,
        }
        #[repr(C)]
        pub struct NetPort {
            pub allowed_access: u64,
            pub port: u64,
        }
        pub const RULE_PATH_BENEATH: u32 = 1;
        pub const RULE_NET_PORT: u32 = 2;
    }

    /// Builds the Landlock ruleset in this process (the system read-only, the workspace, the home and /tmp
    /// writable, TCP only to `proxy_port` when given) and returns its file descriptor; the child applies it.
    #[cfg(target_os = "linux")]
    fn ruleset(writable: &[&Path], listable: &[&Path], proxy_port: Option<u16>) -> Result<i32> {
        use landlock::*;
        let abi = landlock_abi();
        if abi < 1 {
            bail!("Landlock is not available on this kernel");
        }
        let fs = all_fs(abi);
        let attr = RulesetAttr {
            handled_access_fs: fs,
            handled_access_net: if abi >= 4 { NET_BIND | NET_CONNECT } else { 0 },
        };
        let size = if abi >= 4 { std::mem::size_of::<RulesetAttr>() } else { 8 };
        let fd =
            unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, &attr as *const RulesetAttr, size, 0u32) } as i32;
        if fd < 0 {
            bail!("Landlock refused the ruleset: {}", std::io::Error::last_os_error());
        }
        let add = |path: &Path, access: u64| -> Result<()> {
            let Ok(c) = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()) else { return Ok(()) };
            let parent = unsafe { libc::open(c.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
            if parent < 0 {
                // a path this computer does not have
                return Ok(());
            }
            let dir = std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false);
            let access = if dir { access } else { access & (EXECUTE | READ_FILE | (1 << 1) | (1 << 14)) };
            let rule = PathBeneath { allowed_access: access & fs, parent_fd: parent };
            let done = unsafe {
                libc::syscall(libc::SYS_landlock_add_rule, fd, RULE_PATH_BENEATH, &rule as *const PathBeneath, 0u32)
            };
            unsafe { libc::close(parent) };
            if done < 0 {
                bail!("Landlock refused a rule for {}: {}", path.display(), std::io::Error::last_os_error());
            }
            Ok(())
        };
        for system in
            ["/usr", "/bin", "/sbin", "/lib", "/lib64", "/lib32", "/etc", "/opt", "/nix", "/proc", "/sys", "/dev"]
        {
            add(Path::new(system), EXECUTE | READ_FILE | READ_DIR)?;
        }
        for dev in ["/dev/null", "/dev/zero", "/dev/tty", "/dev/urandom", "/dev/random"] {
            add(Path::new(dev), READ_FILE | (1 << 1))?;
        }
        for path in writable {
            add(path, fs)?;
        }
        for path in listable {
            add(path, READ_DIR)?;
        }
        if abi >= 4
            && let Some(port) = proxy_port
        {
            let rule = NetPort { allowed_access: NET_CONNECT, port: port as u64 };
            if unsafe { libc::syscall(libc::SYS_landlock_add_rule, fd, RULE_NET_PORT, &rule as *const NetPort, 0u32) }
                < 0
            {
                bail!("Landlock refused the proxy rule: {}", std::io::Error::last_os_error());
            }
        }
        Ok(fd)
    }

    #[cfg(target_os = "macos")]
    unsafe extern "C" {
        fn sandbox_init(profile: *const libc::c_char, flags: u64, error: *mut *mut libc::c_char) -> libc::c_int;
    }

    /// The Seatbelt profile: deny by default, read the system, write only the workspace, home and temp, and reach
    /// only Cascade's network filter when the network is allowed.
    #[cfg(target_os = "macos")]
    fn profile(
        writable: &[&Path],
        hidden: &[(std::path::PathBuf, bool)],
        reopened: &[&Path],
        proxy_port: Option<u16>,
    ) -> String {
        let quote = |p: &Path| format!("\"{}\"", p.display().to_string().replace('\\', "\\\\").replace('"', "\\\""));
        let writes: Vec<String> = writable.iter().map(|p| format!("(subpath {})", quote(p))).collect();
        // Seatbelt takes the last matching rule, so Cascade's own state is denied after the workspace is allowed,
        // and the command's home (which lives inside `.cascade`) is allowed again after that.
        let denied: Vec<String> = hidden
            .iter()
            .map(|(p, dir)| {
                if *dir {
                    format!("(subpath {})", quote(p.as_path()))
                } else {
                    format!("(literal {})", quote(p.as_path()))
                }
            })
            .collect();
        let deny = if denied.is_empty() {
            String::new()
        } else {
            format!("(deny file-read* file-write* {})", denied.join(" "))
        };
        let again: Vec<String> = reopened.iter().map(|p| format!("(subpath {})", quote(p))).collect();
        let reopen = if again.is_empty() {
            String::new()
        } else {
            format!("(allow file-read* file-write* {})", again.join(" "))
        };
        let net =
            proxy_port.map(|p| format!("(allow network-outbound (remote ip \"localhost:{p}\"))")).unwrap_or_default();
        format!(
            "(version 1)(deny default)(allow process-exec process-fork signal (target same-sandbox))(allow sysctl-read)(allow mach-lookup)(allow ipc-posix-shm)\
             (allow file-read* (subpath \"/usr\") (subpath \"/bin\") (subpath \"/sbin\") (subpath \"/Library\") (subpath \"/System\") (subpath \"/private/etc\") (subpath \"/private/var/db\") (subpath \"/opt\") (subpath \"/dev\") (literal \"/\") (literal \"/etc\") (literal \"/var\") (literal \"/tmp\"))\
             (allow file-read* file-write* {} (subpath \"/private/tmp\") (subpath \"/private/var/folders\") (literal \"/dev/null\") (literal \"/dev/tty\")){deny}{reopen}{net}",
            writes.join(" ")
        )
    }

    /// A High command without a helper program: the child locks itself in before the program starts.
    pub fn command(
        workspace: &Path,
        argv: &[String],
        home: &Path,
        extra: &[(String, String)],
        proxy_port: Option<u16>,
    ) -> Result<tokio::process::Command> {
        let tmp = std::env::temp_dir().join("cascade-sandbox");
        std::fs::create_dir_all(&tmp).context("could not make the sandbox's temp folder")?;
        let mut command = super::low_command(workspace, argv, home, extra);
        command.env("TMPDIR", &tmp);
        let hidden = super::super::protected_paths(workspace);
        #[cfg(target_os = "linux")]
        {
            // Landlock only grants, so the workspace is granted entry by entry, leaving out Cascade's own state;
            // the workspace folder itself can be listed but new files go into its folders, not next to them.
            let base = std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
            let entries: Vec<std::path::PathBuf> = std::fs::read_dir(&base)
                .map(|list| {
                    list.filter_map(|e| e.ok().map(|e| e.path()))
                        .filter(|p| !hidden.iter().any(|(h, _)| h == p))
                        .collect()
                })
                .unwrap_or_default();
            let mut writable: Vec<&Path> = entries.iter().map(|p| p.as_path()).collect();
            writable.push(home);
            writable.push(&tmp);
            let fd = ruleset(&writable, &[base.as_path()], proxy_port)?;
            let isolate_net = proxy_port.is_none();
            unsafe {
                command.pre_exec(move || {
                    // A fresh network namespace leaves only loopback when the network is off, where the kernel
                    // allows it; Landlock below blocks TCP either way on ABI 4 and newer.
                    if isolate_net && libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNET) != 0 {
                        // User namespaces may be turned off; Landlock still applies.
                    }
                    if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    if libc::syscall(libc::SYS_landlock_restrict_self, fd, 0u32) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    libc::close(fd);
                    Ok(())
                });
            }
        }
        #[cfg(target_os = "macos")]
        {
            let base = std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
            let profile = std::ffi::CString::new(profile(&[base.as_path(), home, &tmp], &hidden, &[home], proxy_port))
                .context("the sandbox profile has a NUL byte")?;
            unsafe {
                command.pre_exec(move || {
                    let mut error = std::ptr::null_mut();
                    if sandbox_init(profile.as_ptr(), 0, &mut error) != 0 {
                        return Err(std::io::Error::other("Seatbelt refused the sandbox profile"));
                    }
                    Ok(())
                });
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = (proxy_port, &hidden);
            bail!("no operating-system sandbox on this system; pick Low");
        }
        #[allow(unreachable_code)]
        Ok(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_screens_programs_and_code_and_high_locks_the_filesystem() {
        let dir = extras::tmp::tempdir().unwrap();
        let ws = dir.path();
        let argv = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(screen(&argv(&["rm", "-rf", "x"]), ws, false).is_err());
        assert!(screen(&argv(&["curl", "https://example.com"]), ws, false).is_err());
        assert!(screen(&argv(&["python3", "-c", "import subprocess"]), ws, true).is_err());
        assert!(screen(&argv(&["python3", "-c", "import requests"]), ws, false).is_err());
        assert!(screen(&argv(&["python3", "-c", "import requests"]), ws, true).is_ok());
        std::fs::write(ws.join("ok.py"), "print(sum(range(10)))").unwrap();
        assert!(screen(&argv(&["python3", "ok.py"]), ws, false).is_ok());
        assert!(screen(&argv(&["cargo", "test"]), ws, false).is_ok());
        #[cfg(target_os = "linux")]
        if native::landlock_abi() > 0 {
            let home = ws.join("home");
            std::fs::create_dir_all(&home).unwrap();
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            let outside = std::env::temp_dir().join(format!("cascade-outside-{}", std::process::id()));
            let write = |target: &Path| {
                let script = format!("open({:?},'w').write('x')", target.display().to_string());
                let mut c = native::command(ws, &argv(&["python3", "-c", &script]), &home, &[], None).unwrap();
                let output = rt.block_on(async move { c.output().await }).unwrap();
                (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
            };
            // Landlock cannot deny a path below one it allows, so the workspace is granted entry by entry without
            // Cascade's own state: existing folders and files are writable, new entries at the top level and
            // `.cascade` are not.
            std::fs::create_dir_all(ws.join("src")).unwrap();
            let (inside, error) = write(&ws.join("src").join("inside.txt"));
            assert!(inside, "writing inside the workspace failed: {error}");
            assert!(!write(&ws.join(".cascade").join("settings.json")).0);
            assert!(!write(&outside).0);
            assert!(!outside.exists());
        }
    }
}
