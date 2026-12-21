//! The Windows sandbox: commands run with a restricted low-integrity token (High) or the user's own token (Low), always
//! inside a job object. A High command with the network off runs in an AppContainer with no capabilities instead,
//! which Windows gives no network at all (not even loopback), and which reads only what is granted to it.

use anyhow::{Context, Result, bail, ensure};
use std::collections::HashSet;
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, LocalFree, SetHandleInformation,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACL, CreateRestrictedToken, DISABLE_MAX_PRIVILEGE, GetSecurityDescriptorSacl, LABEL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES, SetTokenInformation,
    TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TokenIntegrityLevel,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_JOB_MEMORY, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD, JOBOBJECT_BASIC_UI_RESTRICTIONS,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcessToken,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, ResumeThread,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
};

const LOW_INTEGRITY: &str = "S-1-16-4096";
const LOW_LABEL: &str = "S:(ML;OICI;NW;;;LW)";
/// Medium integrity, no write up and no read up, protected from the parent's label: low-integrity commands can
/// neither change nor read what carries it, although it sits inside the low-labelled workspace.
const OWN_LABEL: &str = "S:P(ML;OICI;NWNR;;;ME)";
const OWN_FILE_LABEL: &str = "S:P(ML;;NWNR;;;ME)";
const MAX_CAPTURE: usize = 8 << 20;
const KEPT_VARIABLES: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "OS",
    "PROCESSOR_ARCHITECTURE",
    "PROCESSOR_IDENTIFIER",
    "PROCESSOR_LEVEL",
    "PROCESSOR_REVISION",
    "NUMBER_OF_PROCESSORS",
    "USERPROFILE",
    "USERNAME",
    "USERDOMAIN",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "COMMONPROGRAMFILES",
    "COMMONPROGRAMFILES(X86)",
    "ALLUSERSPROFILE",
    "PUBLIC",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "RUSTUP_TOOLCHAIN",
    "JAVA_HOME",
    "GOROOT",
    "GOPATH",
    "PYTHONHOME",
    "NVM_HOME",
    "NVM_SYMLINK",
    "DOTNET_ROOT",
    "VCPKG_ROOT",
    "LANG",
];
const CMD_METACHARACTERS: &[char] = &['&', '|', '<', '>', '^', '%', '!', '"', '(', ')', '\n', '\r'];

static LABELED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
static GRANTED: Mutex<Option<HashSet<(PathBuf, bool)>>> = Mutex::new(None);

/// The AppContainer every offline command shares. One profile, so the folders granted to it stay granted.
const CONTAINER: &str = "Cascade.Sandbox";
/// `HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS)`: the profile was made by an earlier run.
const PROFILE_EXISTS: i32 = 0x800700B7u32 as i32;

/// The SID of Cascade's AppContainer, creating its profile the first time.
struct ContainerSid(PSID);

impl Drop for ContainerSid {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { windows_sys::Win32::Security::FreeSid(self.0) };
        }
    }
}

fn container_sid() -> Result<ContainerSid> {
    use windows_sys::Win32::Security::Isolation::{
        CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
    };
    let name = text(CONTAINER);
    let mut sid: PSID = std::ptr::null_mut();
    let status = unsafe {
        CreateAppContainerProfile(
            name.as_ptr(),
            name.as_ptr(),
            text("Commands Cascade runs with the network off").as_ptr(),
            std::ptr::null(),
            0,
            &mut sid,
        )
    };
    if status == PROFILE_EXISTS {
        let status = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) };
        ensure!(status >= 0 && !sid.is_null(), "finding Cascade's AppContainer failed with HRESULT {status:#x}");
    } else {
        ensure!(
            status >= 0 && !sid.is_null(),
            "creating Cascade's AppContainer failed with HRESULT {status:#x}; this Windows version may not support it"
        );
    }
    Ok(ContainerSid(sid))
}

/// Adds an inheritable allow entry for the AppContainer to a folder's DACL: full access for folders it writes, read
/// and execute for toolchains it runs. Remembered for the session, and harmless to repeat (the same entry merges).
fn grant(sid: PSID, path: &Path, write: bool) -> Result<()> {
    use windows_sys::Win32::Security::Authorization::{
        EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, SetEntriesInAclW, TRUSTEE_IS_SID,
        TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, SUB_CONTAINERS_AND_OBJECTS_INHERIT};
    use windows_sys::Win32::Storage::FileSystem::{FILE_ALL_ACCESS, FILE_GENERIC_EXECUTE};
    let key = (path.to_path_buf(), write);
    // Granting walks the whole tree to pass the entry down, which takes a while in a large toolchain or workspace,
    // so folders granted once are listed and not walked again after a restart. The list lives in LocalAppData, at
    // medium integrity, where sandboxed commands cannot edit it (LocalLow is theirs to write).
    let record = std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("Cascade"))
        .and_then(|d| std::fs::create_dir_all(&d).ok().map(|_| d.join("container-grants")));
    {
        let mut granted = GRANTED.lock().unwrap_or_else(|e| e.into_inner());
        let granted = granted.get_or_insert_with(|| {
            let listed = record.as_ref().and_then(|r| std::fs::read_to_string(r).ok()).unwrap_or_default();
            listed
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .map(|(mode, folder)| (PathBuf::from(folder), mode == "write"))
                .collect()
        });
        if granted.contains(&key) {
            return Ok(());
        }
    }
    let name = wide(path.as_os_str());
    unsafe {
        let mut old: *mut ACL = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let status = GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut old,
            std::ptr::null_mut(),
            &mut descriptor,
        );
        ensure!(status == 0, "reading the permissions of {} failed with Windows error {status}", path.display());
        let _descriptor = Local(descriptor);
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: if write { FILE_ALL_ACCESS } else { FILE_GENERIC_READ | FILE_GENERIC_EXECUTE },
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: std::ptr::null_mut(),
                MultipleTrusteeOperation: 0,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: sid.cast(),
            },
        };
        let mut new: *mut ACL = std::ptr::null_mut();
        let status = SetEntriesInAclW(1, &entry, old, &mut new);
        ensure!(status == 0, "building the permissions of {} failed with Windows error {status}", path.display());
        let _new = Local(new.cast());
        let status = SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            new,
            std::ptr::null(),
        );
        ensure!(status == 0, "letting offline commands use {} failed with Windows error {status}", path.display());
    }
    if let Some(record) = record {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(record) {
            let _ = writeln!(file, "{}\t{}", if write { "write" } else { "read" }, path.display());
        }
    }
    GRANTED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(key);
    Ok(())
}

/// Opens what an offline command needs: the workspace and its temp folder to write, and the folder of the program
/// plus the PATH folders inside the user's profile (toolchains such as Cargo, rustup and Python installs) to read and
/// run. System folders already allow every AppContainer to read them. A toolchain folder Cascade may not change is
/// skipped; the command then reports it cannot find or open it, rather than running without the network wall.
fn grant_container(sid: PSID, workspace: &Path, temp: &Path, programs: &[&Path], path: &str) -> Result<()> {
    grant(sid, workspace, true)?;
    grant(sid, temp, true)?;
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let mut readable: Vec<PathBuf> = programs.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
    if let Some(profile) = &profile {
        readable
            .extend(std::env::split_paths(path).filter(|d| d.is_absolute() && d.starts_with(profile) && d.is_dir()));
    }
    for folder in readable {
        if !folder.starts_with(workspace) {
            let _ = grant(sid, &folder, false);
        }
    }
    Ok(())
}

pub struct Output {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
}

pub struct Limits {
    pub memory: u64,
    pub processes: u32,
    pub timeout: Duration,
    /// High: a low-integrity restricted token; Low: your own token, still in the job object.
    pub restricted: bool,
    /// Whether the command may reach the network. A restricted command without it runs in an AppContainer.
    pub network: bool,
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn text(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn last_error(what: &str) -> anyhow::Error {
    anyhow::anyhow!("{what} failed with Windows error {}", unsafe { GetLastError() })
}

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0) };
        }
    }
}

struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0) };
        }
    }
}

pub fn label_low(path: &Path) -> Result<()> {
    let canonical = std::fs::canonicalize(path)?;
    {
        let done = LABELED.lock().unwrap_or_else(|e| e.into_inner());
        if done.as_ref().is_some_and(|d| d.contains(&canonical)) {
            return Ok(());
        }
    }
    let marker = canonical.join(".cascade").join("sandbox-label");
    if marker.is_file() {
        LABELED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(canonical);
        return Ok(());
    }
    unsafe {
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text(LOW_LABEL).as_ptr(),
            1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(last_error("building the low-integrity label"));
        }
        let _descriptor = Local(descriptor);
        let (mut present, mut defaulted) = (0, 0);
        let mut sacl: *mut ACL = std::ptr::null_mut();
        if GetSecurityDescriptorSacl(descriptor, &mut present, &mut sacl, &mut defaulted) == 0 {
            return Err(last_error("reading the low-integrity label"));
        }
        let status = SetNamedSecurityInfoW(
            wide(canonical.as_os_str()).as_ptr(),
            SE_FILE_OBJECT,
            LABEL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            sacl,
        );
        ensure!(
            status == 0,
            "letting sandboxed commands write to {} failed with Windows error {status}",
            canonical.display()
        );
    }
    let _ = std::fs::create_dir_all(canonical.join(".cascade"));
    let _ = std::fs::write(&marker, b"low");
    LABELED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(canonical);
    Ok(())
}

/// Puts a label on one file or folder; `label` is SDDL holding only a mandatory-label SACL.
fn set_label(path: &Path, label: &str, protected: bool) -> Result<()> {
    use windows_sys::Win32::Security::PROTECTED_SACL_SECURITY_INFORMATION;
    unsafe {
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text(label).as_ptr(),
            1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(last_error("building an integrity label"));
        }
        let _descriptor = Local(descriptor);
        let (mut present, mut defaulted) = (0, 0);
        let mut sacl: *mut ACL = std::ptr::null_mut();
        if GetSecurityDescriptorSacl(descriptor, &mut present, &mut sacl, &mut defaulted) == 0 {
            return Err(last_error("reading an integrity label"));
        }
        let info = LABEL_SECURITY_INFORMATION | if protected { PROTECTED_SACL_SECURITY_INFORMATION } else { 0 };
        let status = SetNamedSecurityInfoW(
            wide(path.as_os_str()).as_ptr(),
            SE_FILE_OBJECT,
            info,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            sacl,
        );
        ensure!(status == 0, "labelling {} failed with Windows error {status}", path.display());
    }
    Ok(())
}

/// Keeps Cascade's own state (see `security::protected_paths`) at medium integrity, so a low-integrity command can
/// neither read nor change it even though the workspace around it is labelled low. Runs before every command,
/// because a folder created since the last run would otherwise inherit the workspace's low label.
pub fn protect_own(workspace: &Path) -> Result<()> {
    for (path, dir) in super::protected_paths(workspace) {
        set_label(&path, if dir { OWN_LABEL } else { OWN_FILE_LABEL }, true)?;
    }
    // The command's own home and outputs live inside `.cascade`; they go back to low so it can still use them.
    if let Ok(environment) = super::environment::Environment::for_workspace(workspace) {
        for folder in [&environment.home, &environment.outputs] {
            if folder.is_dir() {
                set_label(folder, LOW_LABEL, true)?;
            }
        }
    }
    Ok(())
}

fn low_token() -> Result<Owned> {
    unsafe {
        let mut current: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT,
            &mut current,
        ) == 0
        {
            return Err(last_error("opening the Cascade process token"));
        }
        let current = Owned(current);
        let mut restricted: HANDLE = std::ptr::null_mut();
        if CreateRestrictedToken(
            current.0,
            DISABLE_MAX_PRIVILEGE,
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            &mut restricted,
        ) == 0
        {
            return Err(last_error("creating a restricted token"));
        }
        let restricted = Owned(restricted);
        let mut sid: PSID = std::ptr::null_mut();
        if ConvertStringSidToSidW(text(LOW_INTEGRITY).as_ptr(), &mut sid) == 0 {
            return Err(last_error("building the low-integrity SID"));
        }
        let _sid = Local(sid);
        let label =
            TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: SE_GROUP_INTEGRITY as u32 } };
        if SetTokenInformation(
            restricted.0,
            TokenIntegrityLevel,
            (&label as *const TOKEN_MANDATORY_LABEL).cast(),
            std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32,
        ) == 0
        {
            return Err(last_error("lowering the token integrity"));
        }
        Ok(restricted)
    }
}

/// A plain copy of Cascade's own token, for the Low sandbox (still inside the job object).
fn own_token() -> Result<Owned> {
    unsafe {
        let mut current: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT,
            &mut current,
        ) == 0
        {
            return Err(last_error("opening the Cascade process token"));
        }
        let current = Owned(current);
        let mut copy: HANDLE = std::ptr::null_mut();
        if CreateRestrictedToken(current.0, 0, 0, std::ptr::null(), 0, std::ptr::null(), 0, std::ptr::null(), &mut copy)
            == 0
        {
            return Err(last_error("copying the process token"));
        }
        Ok(Owned(copy))
    }
}

fn job(limits: &Limits) -> Result<Owned> {
    unsafe {
        let job = Owned(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
        if job.0.is_null() {
            return Err(last_error("creating the job object"));
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_JOB_MEMORY
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        info.BasicLimitInformation.ActiveProcessLimit = limits.processes.max(1);
        info.JobMemoryLimit = limits.memory.max(256 << 20) as usize;
        if SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&info) as u32,
        ) == 0
        {
            return Err(last_error("limiting the job object"));
        }
        let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        if SetInformationJobObject(
            job.0,
            JobObjectBasicUIRestrictions,
            (&ui as *const JOBOBJECT_BASIC_UI_RESTRICTIONS).cast(),
            std::mem::size_of_val(&ui) as u32,
        ) == 0
        {
            return Err(last_error("restricting the job's desktop access"));
        }
        Ok(job)
    }
}

fn pipe() -> Result<(Owned, Owned)> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    let (mut read, mut write): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
    unsafe {
        if CreatePipe(&mut read, &mut write, &attributes, 0) == 0 {
            return Err(last_error("creating an output pipe"));
        }
        SetHandleInformation(read, HANDLE_FLAG_INHERIT, 0);
    }
    Ok((Owned(read), Owned(write)))
}

fn null_input() -> Result<Owned> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    let handle = unsafe {
        CreateFileW(
            text("NUL").as_ptr(),
            FILE_GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &attributes,
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(last_error("opening NUL for input"));
    }
    Ok(Owned(handle))
}

fn drain(handle: Owned) -> std::thread::JoinHandle<Vec<u8>> {
    let raw = handle.0 as usize;
    std::mem::forget(handle);
    std::thread::spawn(move || {
        let handle = Owned(raw as HANDLE);
        let mut out = Vec::new();
        let mut chunk = [0u8; 16 * 1024];
        loop {
            let mut read = 0u32;
            if unsafe { ReadFile(handle.0, chunk.as_mut_ptr(), chunk.len() as u32, &mut read, std::ptr::null_mut()) }
                == 0
                || read == 0
            {
                break;
            }
            if out.len() < MAX_CAPTURE {
                out.extend_from_slice(&chunk[..read as usize]);
            }
        }
        out
    })
}

fn quote(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '\n', '\u{b}', '"']) {
        return argument.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in argument.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

fn resolve(program: &str, workspace: &Path, path: &str) -> Result<PathBuf> {
    let extensions = [".exe", ".com", ".cmd", ".bat"];
    let has_extension = Path::new(program).extension().is_some();
    let candidates = |base: PathBuf| -> Option<PathBuf> {
        if has_extension {
            return base.is_file().then_some(base);
        }
        extensions.iter().map(|e| PathBuf::from(format!("{}{e}", base.display()))).find(|p| p.is_file())
    };
    if program.contains(['/', '\\']) {
        let joined = crate::tools::workspace_path(workspace, program)?;
        return candidates(joined).with_context(|| format!("{program} was not found in the workspace"));
    }
    std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .find_map(|dir| candidates(dir.join(program)))
        .with_context(|| format!("{program} was not found on PATH"))
}

fn environment(temp: &Path, extra: &[(String, String)]) -> Vec<u16> {
    let mut pairs: Vec<(String, String)> =
        std::env::vars().filter(|(k, _)| KEPT_VARIABLES.iter().any(|kept| kept.eq_ignore_ascii_case(k))).collect();
    let temp = temp.display().to_string();
    pairs.extend([("TEMP".to_string(), temp.clone()), ("TMP".to_string(), temp)]);
    pairs.extend(extra.iter().cloned());
    pairs.sort_by_key(|(k, _)| k.to_ascii_uppercase());
    pairs.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    let mut block: Vec<u16> = Vec::new();
    for (key, value) in pairs {
        block.extend(format!("{key}={value}").encode_utf16());
        block.push(0);
    }
    block.push(0);
    block
}

pub fn run(workspace: &Path, argv: &[String], extra_env: &[(String, String)], limits: &Limits) -> Result<Output> {
    ensure!(!argv.is_empty(), "no command given");
    if limits.restricted {
        label_low(workspace)?;
        protect_own(workspace)?;
    }
    let temp = dirs_low()?.join("tmp");
    std::fs::create_dir_all(&temp)?;
    let path = std::env::var("PATH").unwrap_or_default();
    let program = resolve(&argv[0], workspace, &path)?;
    let program_path = program.clone();
    let script = program.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut command_line = String::new();
    let application = if script {
        if let Some(bad) = argv[1..].iter().find(|a| a.contains(CMD_METACHARACTERS)) {
            bail!(
                "{} is a batch script, and the argument {bad:?} contains characters the Windows command processor would interpret; pass plain arguments",
                program.display()
            );
        }
        let system = std::env::var("SYSTEMROOT").unwrap_or_else(|_| "C:\\Windows".into());
        let interpreter = PathBuf::from(system).join("System32").join("cmd.exe");
        command_line.push_str(&format!(
            "{} /d /s /c \"{}",
            quote(&interpreter.display().to_string()),
            quote(&program.display().to_string())
        ));
        for argument in &argv[1..] {
            command_line.push(' ');
            command_line.push_str(&quote(argument));
        }
        command_line.push('"');
        interpreter
    } else {
        command_line.push_str(&quote(&program.display().to_string()));
        for argument in &argv[1..] {
            command_line.push(' ');
            command_line.push_str(&quote(argument));
        }
        program
    };
    let canonical = std::fs::canonicalize(workspace)?;
    let container = if limits.restricted && !limits.network {
        let sid = container_sid()?;
        grant_container(sid.0, &canonical, &temp, &[&program_path, &application], &path)?;
        Some(sid)
    } else {
        None
    };
    let token = match (&container, limits.restricted) {
        (Some(_), _) => None,
        (None, true) => Some(low_token()?),
        (None, false) => Some(own_token()?),
    };
    let job = job(limits)?;
    let (out_read, out_write) = pipe()?;
    let (err_read, err_write) = pipe()?;
    let input = null_input()?;
    let mut environment = environment(&temp, extra_env);
    let mut command_line: Vec<u16> = command_line.encode_utf16().chain(std::iter::once(0)).collect();
    let application = wide(application.as_os_str());
    let directory = wide(canonical.as_os_str());
    let inherited = [input.0, out_write.0, err_write.0];
    let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    unsafe {
        let count = if container.is_some() { 2 } else { 1 };
        let mut size = 0usize;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &mut size);
        // usize storage keeps the list pointer-aligned.
        let mut storage = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
        let list: LPPROC_THREAD_ATTRIBUTE_LIST = storage.as_mut_ptr().cast();
        if InitializeProcThreadAttributeList(list, count, 0, &mut size) == 0 {
            return Err(last_error("preparing the process attributes"));
        }
        let updated = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            inherited.as_ptr().cast(),
            std::mem::size_of_val(&inherited),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if updated == 0 {
            DeleteProcThreadAttributeList(list);
            return Err(last_error("limiting inherited handles"));
        }
        // No capabilities: no internetClient, privateNetworkClientServer or loopback, so no network of any kind.
        let capabilities = SECURITY_CAPABILITIES {
            AppContainerSid: container.as_ref().map_or(std::ptr::null_mut(), |sid| sid.0),
            Capabilities: std::ptr::null_mut(),
            CapabilityCount: 0,
            Reserved: 0,
        };
        if container.is_some() {
            let updated = UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
                (&capabilities as *const SECURITY_CAPABILITIES).cast(),
                std::mem::size_of::<SECURITY_CAPABILITIES>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if updated == 0 {
                DeleteProcThreadAttributeList(list);
                return Err(last_error("placing the command in its AppContainer"));
            }
        }
        let mut startup: STARTUPINFOEXW = std::mem::zeroed();
        startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = input.0;
        startup.StartupInfo.hStdOutput = out_write.0;
        startup.StartupInfo.hStdError = err_write.0;
        startup.lpAttributeList = list;
        let flags = CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT;
        let created = match &token {
            Some(token) => CreateProcessAsUserW(
                token.0,
                application.as_ptr(),
                command_line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                flags,
                environment.as_mut_ptr().cast(),
                directory.as_ptr(),
                &startup.StartupInfo,
                &mut process,
            ),
            None => CreateProcessW(
                application.as_ptr(),
                command_line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                flags,
                environment.as_mut_ptr().cast(),
                directory.as_ptr(),
                &startup.StartupInfo,
                &mut process,
            ),
        };
        DeleteProcThreadAttributeList(list);
        if created == 0 {
            return Err(last_error("starting the sandboxed command"));
        }
    }
    let child = Owned(process.hProcess);
    let thread = Owned(process.hThread);
    unsafe {
        if AssignProcessToJobObject(job.0, child.0) == 0 {
            TerminateJobObject(job.0, 1);
            windows_sys::Win32::System::Threading::TerminateProcess(child.0, 1);
            return Err(last_error("placing the command in its job object"));
        }
        ResumeThread(thread.0);
    }
    drop((out_write, err_write, input));
    let stdout = drain(out_read);
    let stderr = drain(err_read);
    let waited = unsafe { WaitForSingleObject(child.0, limits.timeout.as_millis().min(u32::MAX as u128 - 1) as u32) };
    let timed_out = waited == WAIT_TIMEOUT;
    let mut code = 0u32;
    let finished = !timed_out && unsafe { GetExitCodeProcess(child.0, &mut code) } != 0;
    unsafe { TerminateJobObject(job.0, 1) };
    Ok(Output {
        code: finished.then_some(code as i32),
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
        timed_out,
    })
}

fn dirs_low() -> Result<PathBuf> {
    let profile = std::env::var_os("USERPROFILE").context("USERPROFILE is not set")?;
    let folder = PathBuf::from(profile).join("AppData").join("LocalLow").join("Cascade");
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::quote;

    #[test]
    fn arguments_are_quoted_like_the_c_runtime_expects() {
        assert_eq!(quote("plain"), "plain");
        assert_eq!(quote("two words"), "\"two words\"");
        assert_eq!(quote("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote("C:\\dir with space\\"), "\"C:\\dir with space\\\\\"");
        assert_eq!(quote(""), "\"\"");
    }
}
