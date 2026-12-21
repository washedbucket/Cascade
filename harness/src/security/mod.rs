//! The sandbox and permission levels: which backend runs commands on this system, the assistant's own environment,
//! restore points and the security modules.

pub mod audit;
pub mod authfile;
pub mod environment;
pub mod guard;
pub mod job;
pub mod leak;
pub mod level;
pub mod restore;
#[cfg(windows)]
pub mod windows;

use anyhow::{Result, bail};
use clap::Subcommand;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

const SANDBOX_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
const MAX_ARGS: usize = 256;
const MAX_ARG_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxBackend {
    Bwrap,
    Systemd,
    Unavailable,
}

#[derive(Debug, Clone)]
pub struct Sandbox {
    pub workspace: PathBuf,
    pub write: bool,
    pub network: crate::config::NetworkMode,
    pub memory_max_bytes: u64,
    pub cpu_quota_percent: u32,
    pub pids_max: u32,
}

impl Sandbox {
    pub fn backend() -> SandboxBackend {
        if !cfg!(target_os = "linux") {
            return SandboxBackend::Unavailable;
        }
        if which("bwrap").is_some() {
            return SandboxBackend::Bwrap;
        }
        if which("systemd-run").is_some() && running_as_root() {
            return SandboxBackend::Systemd;
        }
        SandboxBackend::Unavailable
    }

    pub fn command(&self, argv: &[String]) -> Result<Command> {
        validate_argv(argv)?;
        if !self.workspace.is_dir() {
            bail!("workspace does not exist");
        }
        match Self::backend() {
            SandboxBackend::Bwrap => Ok(self.bwrap(argv)),
            SandboxBackend::Systemd => Ok(self.systemd(argv)),
            SandboxBackend::Unavailable => {
                bail!("no supported native sandbox backend is available; refusing to run unsandboxed")
            }
        }
    }

    /// A command for the assistant's own environment (`environment::Environment`): its image when
    /// one is installed, a persistent home, an outputs folder and a storage quota.
    pub fn agent_command(&self, argv: &[String], env: &environment::Environment) -> Result<Command> {
        validate_argv(argv)?;
        if !self.workspace.is_dir() {
            bail!("workspace does not exist");
        }
        env.check_quota()?;
        match Self::backend() {
            SandboxBackend::Bwrap => Ok(self.bwrap_with(argv, Some(env))),
            SandboxBackend::Systemd => Ok(self.systemd_with(argv, Some(env))),
            SandboxBackend::Unavailable => {
                bail!("no supported native sandbox backend is available; refusing to run unsandboxed")
            }
        }
    }

    fn network_allowed(&self) -> bool {
        matches!(self.network, crate::config::NetworkMode::Allow)
    }

    fn bwrap(&self, argv: &[String]) -> Command {
        self.bwrap_with(argv, None)
    }

    fn bwrap_with(&self, argv: &[String], env: Option<&environment::Environment>) -> Command {
        let mut command = Command::new("bwrap");
        let home = if env.is_some() { "/home/cascade" } else { "/workspace" };
        let path =
            if env.is_some() { format!("/home/cascade/.local/bin:{SANDBOX_PATH}") } else { SANDBOX_PATH.to_string() };
        command.env_clear().env("PATH", path).env("HOME", home).env("LANG", "C.UTF-8");
        command.args([
            "--die-with-parent",
            "--new-session",
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-uts",
            "--unshare-user-try",
            "--unshare-cgroup-try",
            "--cap-drop",
            "ALL",
        ]);
        command.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
        match env.and_then(|e| e.image.as_ref()) {
            Some(image) => {
                // The image's own system, read only; this computer's /usr and /etc are not visible.
                for dir in ["usr", "bin", "sbin", "lib", "lib64", "lib32", "etc", "opt", "var"] {
                    command.arg("--ro-bind-try").arg(image.join(dir)).arg(format!("/{dir}"));
                }
                if self.network_allowed() {
                    command.args([
                        "--ro-bind-try",
                        "/etc/resolv.conf",
                        "/etc/resolv.conf",
                        "--ro-bind-try",
                        "/etc/ssl/certs",
                        "/etc/ssl/certs",
                    ]);
                } else {
                    command.arg("--unshare-net");
                }
            }
            None => {
                command.args(["--ro-bind", "/usr", "/usr"]);
                for path in ["/bin", "/sbin", "/lib", "/lib64", "/etc/ld.so.cache", "/etc/alternatives"] {
                    command.args(["--ro-bind-try", path, path]);
                }
                if self.network_allowed() {
                    for path in ["/etc/resolv.conf", "/etc/hosts", "/etc/ssl", "/etc/ca-certificates"] {
                        command.args(["--ro-bind-try", path, path]);
                    }
                } else {
                    command.arg("--unshare-net");
                }
            }
        }
        command.arg(if self.write { "--bind" } else { "--ro-bind" }).arg(&self.workspace).arg("/workspace");
        // Cascade's own state is hidden: an empty, throw-away folder over each of its folders and an empty file over
        // each of its files, mounted after the workspace so they sit on top of it.
        let base = std::fs::canonicalize(&self.workspace).unwrap_or_else(|_| self.workspace.clone());
        for (path, dir) in protected_paths(&self.workspace) {
            let Ok(relative) = path.strip_prefix(&base) else { continue };
            let inside = Path::new("/workspace").join(relative);
            if dir {
                command.arg("--tmpfs").arg(inside);
            } else {
                command.arg("--ro-bind").arg("/dev/null").arg(inside);
            }
        }
        if let Some(env) = env {
            command.arg("--bind").arg(&env.home).arg("/home/cascade");
            command.arg("--bind").arg(&env.outputs).arg("/outputs");
        }
        command.args(["--chdir", "/workspace", "--"]);
        // File size and core dump limits for the assistant's commands, when prlimit is there.
        if env.is_some()
            && env
                .and_then(|e| e.image.as_ref())
                .map_or(Path::new("/usr/bin/prlimit").exists(), |image| image.join("usr/bin/prlimit").exists())
        {
            command.args(["prlimit", "--fsize=8589934592", "--core=0", "--"]);
        }
        command.args(argv);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        command
    }

    fn systemd(&self, argv: &[String]) -> Command {
        self.systemd_with(argv, None)
    }

    fn systemd_with(&self, argv: &[String], env: Option<&environment::Environment>) -> Command {
        let mut command = Command::new("systemd-run");
        command.env_clear().env("PATH", SANDBOX_PATH);
        command.args(["--wait", "--collect", "--pipe", "--quiet"]);
        command.args([
            "--property=NoNewPrivileges=yes",
            "--property=PrivateTmp=yes",
            "--property=PrivateDevices=yes",
            "--property=ProtectSystem=strict",
            "--property=ProtectHome=tmpfs",
            "--property=ProtectKernelTunables=yes",
            "--property=ProtectKernelModules=yes",
            "--property=ProtectKernelLogs=yes",
            "--property=ProtectControlGroups=yes",
            "--property=RestrictSUIDSGID=yes",
            "--property=RestrictNamespaces=yes",
            "--property=RestrictRealtime=yes",
            "--property=LockPersonality=yes",
            "--property=CapabilityBoundingSet=",
        ]);
        command.arg(format!("--property=MemoryMax={}", self.memory_max_bytes));
        command.arg(format!("--property=CPUQuota={}%", self.cpu_quota_percent));
        command.arg(format!("--property=TasksMax={}", self.pids_max));
        command.arg(format!("--property=WorkingDirectory={}", self.workspace.display()));
        let bind = if self.write { "BindPaths" } else { "BindReadOnlyPaths" };
        command.arg(format!("--property={bind}={}", self.workspace.display()));
        for (path, dir) in protected_paths(&self.workspace) {
            if dir {
                command.arg(format!("--property=TemporaryFileSystem={}:ro", path.display()));
            } else {
                command.arg(format!("--property=InaccessiblePaths={}", path.display()));
            }
        }
        command.arg(format!("--setenv=PATH={SANDBOX_PATH}"));
        match env {
            Some(env) => {
                command.arg(format!("--property=BindPaths={}:/home/cascade", env.home.display()));
                command.arg(format!("--property=BindPaths={}:/outputs", env.outputs.display()));
                command.arg("--setenv=HOME=/home/cascade");
            }
            None => {
                command.arg(format!("--setenv=HOME={}", self.workspace.display()));
            }
        }
        if !self.network_allowed() {
            command.arg("--property=PrivateNetwork=yes");
        }
        command.arg("--");
        command.args(argv);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        command
    }
}

/// Folders Cascade keeps its own state in, by their name under the data folder: settings, network policy, MCP servers
/// and the vault key (`.cascade`), mods injected into the app windows (`profile`), the update server, its signing key
/// and kept installers (`updates`, `updates.json`), permission-file approvals, project memory, converted models and
/// expert-usage statistics. A command that could write one of these could switch off its own sandbox, run script in
/// the app window or have Cascade install another program, so every backend hides or locks them.
const OWN_DIRS: &[&str] = &[".cascade", "profile", "updates", "projects", "converted", "usage"];
const OWN_FILES: &[&str] = &["updates.json", "auth-approvals.json"];

/// What sandboxed commands may not see or change inside `workspace`, as (path, is a folder). `.cascade` is always on
/// the list; the others only when the workspace is Cascade's data folder itself (the desktop app's default), so a
/// project that happens to have a `projects` folder keeps it. Missing entries are created first (empty folders and
/// empty files, which every reader treats as absent) so a command cannot plant one where none existed yet.
pub fn protected_paths(workspace: &Path) -> Vec<(PathBuf, bool)> {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let workspace = canonical(workspace);
    let data_root = workspace == canonical(&crate::config::root());
    let mut out = Vec::new();
    for name in OWN_DIRS {
        if *name == ".cascade" || data_root {
            let path = workspace.join(name);
            let _ = std::fs::create_dir_all(&path);
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
                out.push((path, true));
            }
        }
    }
    if data_root {
        for name in OWN_FILES {
            let path = workspace.join(name);
            if !path.exists() {
                let _ = std::fs::OpenOptions::new().write(true).create_new(true).open(&path);
            }
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                out.push((path, false));
            }
        }
    }
    out
}

/// Whether an argument names one of the protected paths (for Low, which runs commands as the user and can only
/// refuse by looking at the arguments).
pub fn names_protected(workspace: &Path, argument: &str) -> bool {
    let value = argument.split_once('=').map(|(_, v)| v).unwrap_or(argument);
    let path = Path::new(value);
    let base = std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let joined = if path.is_absolute() { path.to_path_buf() } else { base.join(path) };
    let resolved = std::fs::canonicalize(&joined).unwrap_or(joined);
    let normalized: PathBuf = resolved.components().fold(PathBuf::new(), |mut acc, c| {
        match c {
            std::path::Component::ParentDir => {
                acc.pop();
            }
            std::path::Component::CurDir => {}
            other => acc.push(other),
        }
        acc
    });
    protected_paths(workspace).iter().any(|(p, _)| normalized.starts_with(p))
}

fn running_as_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find(|l| l.starts_with("Uid:"))
                .and_then(|l| l.split_whitespace().nth(2).map(|uid| uid == "0"))
        })
        .unwrap_or(false)
}

pub fn commands_available() -> bool {
    cfg!(windows) || Sandbox::backend() != SandboxBackend::Unavailable
}

pub fn validate_argv(argv: &[String]) -> Result<()> {
    if argv.is_empty() || argv[0].trim().is_empty() {
        bail!("command is empty");
    }
    if argv.len() > MAX_ARGS || argv.iter().map(String::len).sum::<usize>() > MAX_ARG_BYTES {
        bail!("command line is too large");
    }
    if argv.iter().any(|x| x.contains('\0')) {
        bail!("arguments must not contain NUL bytes");
    }
    if argv.iter().any(|x| {
        x.contains("&&")
            || x.contains("||")
            || x.contains(';')
            || x.contains("$(")
            || x.contains('`')
            || x.contains('>')
            || x.contains('<')
    }) {
        bail!("shell operators are not allowed");
    }
    let program = Path::new(&argv[0]).file_name().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
    let program = program.strip_suffix(".exe").unwrap_or(&program);
    let exact = [
        "sh",
        "bash",
        "zsh",
        "fish",
        "dash",
        "ash",
        "ksh",
        "mksh",
        "csh",
        "tcsh",
        "busybox",
        "toybox",
        "cmd",
        "powershell",
        "pwsh",
        "env",
        "xargs",
        "nohup",
        "setsid",
        "sudo",
        "su",
        "doas",
        "pkexec",
        "chroot",
        "nsenter",
        "unshare",
        "node",
        "deno",
        "bun",
        "osascript",
        "tclsh",
        "wish",
        // Windows programs that run scripts or load code given as an argument ("living off the land").
        "wscript",
        "cscript",
        "mshta",
        "rundll32",
        "regsvr32",
        "msbuild",
        "installutil",
        "regasm",
        "regsvcs",
        "wmic",
        "forfiles",
        "msiexec",
        "hh",
        "odbcconf",
        "pcalua",
        "scriptrunner",
        "wsl",
        "bash.exe",
        // Text tools that can run programs from their script (awk's system(), GNU sed's e command).
        "awk",
        "gawk",
        "mawk",
        "nawk",
    ];
    let families = ["python", "perl", "ruby", "php", "lua"];
    if exact.contains(&program)
        || families
            .iter()
            .any(|f| program.strip_prefix(f).is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit() || b == b'.')))
    {
        bail!("interpreter and privilege commands are not allowed in the direct executor");
    }
    Ok(())
}

#[derive(Subcommand, Debug)]
pub enum SandboxCommand {
    Check,
    Plan,
    /// The assistant's environment: image, storage use and quota.
    #[doc = " The assistant's environment: image, storage use and quota."]
    Status,
    /// Install a Linux rootfs tarball (.tar or .tar.gz) as the assistant's system image.
    #[doc = " Install a Linux rootfs tarball (.tar or .tar.gz) as the assistant's system image."]
    Image {
        archive: PathBuf,
    },
    /// Go back to a read-only view of this computer's system.
    #[doc = " Go back to a read-only view of this computer's system."]
    RemoveImage,
    /// Empty the persistent home folder (installed tools and caches).
    #[doc = " Empty the persistent home folder (installed tools and caches)."]
    Reset,
    /// Empty the outputs folder.
    #[doc = " Empty the outputs folder."]
    ClearOutputs,
    /// Set the storage quota in gigabytes.
    #[doc = " Set the storage quota in gigabytes."]
    Quota {
        gigabytes: u64,
    },
}

pub async fn handle(workspace: &Path, cmd: SandboxCommand) -> Result<()> {
    let hw = crate::hardware::detect();
    let env = || environment::Environment::for_workspace(workspace);
    match cmd {
        SandboxCommand::Status => println!("{}", serde_json::to_string_pretty(&environment::status(workspace)?)?),
        SandboxCommand::Image { archive } => {
            println!("installed {} files", environment::import_image(workspace, &archive)?)
        }
        SandboxCommand::RemoveImage => env()?.remove_image()?,
        SandboxCommand::Reset => env()?.reset_home()?,
        SandboxCommand::ClearOutputs => env()?.clear_outputs()?,
        SandboxCommand::Quota { gigabytes } => env()?.set_quota(gigabytes << 30)?,
        SandboxCommand::Check => println!("backend={:?}", Sandbox::backend()),
        SandboxCommand::Plan => {
            let ram = (hw.ram_available_bytes as f64 * 0.55) as u64;
            println!(
                "backend={:?}\nmemory_max_bytes={}\ncpu_quota_percent={}\npids_max={}\nnetwork=deny",
                Sandbox::backend(),
                ram,
                (hw.cpu_threads as u32 * 100).max(100),
                128
            );
        }
    }
    Ok(())
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths).find_map(|dir| {
            let p = dir.join(name);
            if p.is_file() { Some(p) } else { None }
        })
    })
}
