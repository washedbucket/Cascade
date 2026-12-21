//! The agent's own computer, in the spirit of a sandboxed environment: commands the
//! assistant runs get
//!
//! - **an image**: a root file system of their own (any Linux rootfs tarball, such as a Debian or
//!   Alpine minirootfs, or `docker export` of a container), so tools and versions are the same on
//!   every run and nothing from this computer's /usr is visible; without one, this computer's system
//!   folders are mounted read only;
//! - **storage**: a persistent home folder (`/home/cascade`, where installed packages, caches and
//!   dotfiles stay between runs) and `/outputs` for files meant for the user, both under a size quota;
//! - **limits**: memory, file size and core dumps capped (with `prlimit`), besides the sandbox's
//!   network, process and file-system isolation.
//!
//! Everything lives in `<workspace>/.cascade/sandbox` and can be reset at any time.

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const DEFAULT_QUOTA: u64 = 10 << 30;
const MAX_IMAGE_BYTES: u64 = 8 << 30;

#[derive(Debug, Clone)]
pub struct Environment {
    pub root: PathBuf,
    pub home: PathBuf,
    pub outputs: PathBuf,
    pub image: Option<PathBuf>,
    pub quota: u64,
}

impl Environment {
    pub fn for_workspace(workspace: &Path) -> Result<Self> {
        let root = workspace.join(".cascade").join("sandbox");
        let (home, outputs, image_dir) = (root.join("home"), root.join("outputs"), root.join("image"));
        std::fs::create_dir_all(&home)?;
        std::fs::create_dir_all(&outputs)?;
        let image = image_dir.join("usr").is_dir().then_some(image_dir);
        let quota = std::fs::read_to_string(root.join("quota"))
            .ok()
            .and_then(|q| q.trim().parse().ok())
            .unwrap_or(DEFAULT_QUOTA);
        Ok(Self { root, home, outputs, image, quota })
    }

    /// Bytes used by the home folder and the outputs.
    pub fn usage(&self) -> u64 {
        size(&self.home) + size(&self.outputs)
    }

    pub fn check_quota(&self) -> Result<()> {
        let used = self.usage();
        ensure!(
            used < self.quota,
            "the sandbox storage is full ({} of {} MB); clear it under /sandbox",
            used >> 20,
            self.quota >> 20
        );
        Ok(())
    }

    pub fn set_quota(&self, bytes: u64) -> Result<()> {
        ensure!((256 << 20..=1 << 40).contains(&bytes), "the quota must be between 256 MB and 1 TB");
        crate::config::write_atomic(&self.root.join("quota"), bytes.to_string().as_bytes())
    }

    pub fn reset_home(&self) -> Result<()> {
        let _ = std::fs::remove_dir_all(&self.home);
        std::fs::create_dir_all(&self.home)?;
        Ok(())
    }

    pub fn clear_outputs(&self) -> Result<()> {
        let _ = std::fs::remove_dir_all(&self.outputs);
        std::fs::create_dir_all(&self.outputs)?;
        Ok(())
    }

    pub fn remove_image(&self) -> Result<()> {
        let _ = std::fs::remove_dir_all(self.root.join("image"));
        Ok(())
    }

    /// The text the assistant gets about its environment.
    pub fn describe(&self) -> String {
        format!(
            "Commands run in Cascade's sandbox on {}: the workspace is /workspace, your home /home/cascade keeps installed tools, packages and caches between runs, and files you make for the user belong in /outputs (they appear in Cascade's sandbox folder). Storage is limited to {} GB in all.",
            if self.image.is_some() { "its own system image" } else { "a read-only view of this computer's system" },
            self.quota >> 30
        )
    }
}

fn size(path: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() => stack.push(entry.path()),
                Ok(m) => total += m.len(),
                Err(_) => {}
            }
        }
    }
    total
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub backend: String,
    pub image: bool,
    pub image_name: String,
    pub used_bytes: u64,
    pub quota_bytes: u64,
    pub home: String,
    pub outputs: String,
}

pub fn status(workspace: &Path) -> Result<Status> {
    let env = Environment::for_workspace(workspace)?;
    let name = env
        .image
        .as_ref()
        .and_then(|i| std::fs::read_to_string(i.join("etc").join("os-release")).ok())
        .and_then(|text| {
            text.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
        })
        .unwrap_or_default();
    Ok(Status {
        backend: format!("{:?}", super::Sandbox::backend()),
        image: env.image.is_some(),
        image_name: name,
        used_bytes: env.usage(),
        quota_bytes: env.quota,
        home: env.home.display().to_string(),
        outputs: env.outputs.display().to_string(),
    })
}

/// A path inside an archive, made relative and checked: no absolute paths, no `..`.
fn clean(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in Path::new(name.trim_start_matches("./").trim_start_matches('/')).components() {
        match part {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Refuses to write through a symbolic link an earlier archive entry created, which could point
/// outside the image.
fn no_links_above(root: &Path, relative: &Path) -> Result<()> {
    let mut at = root.to_path_buf();
    if let Some(parent) = relative.parent() {
        for part in parent.components() {
            at.push(part);
            if std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                bail!("the archive writes through a link at {}", at.display());
            }
        }
    }
    Ok(())
}

fn octal(field: &[u8]) -> u64 {
    if field.first().is_some_and(|b| b & 0x80 != 0) {
        // GNU base-256 for large sizes.
        return field[1..].iter().fold(0u64, |a, b| a << 8 | *b as u64);
    }
    let text: String = field.iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
    u64::from_str_radix(text.trim(), 8).unwrap_or(0)
}

fn text(field: &[u8]) -> String {
    String::from_utf8_lossy(&field[..field.iter().position(|b| *b == 0).unwrap_or(field.len())]).into_owned()
}

/// Extracts a rootfs tarball (plain or gzip) into `target`: regular files, folders, symbolic and hard
/// links; device files and anything that would leave `target` are skipped. Returns the file count.
pub fn extract_tar(reader: impl Read, target: &Path) -> Result<usize> {
    let mut reader = reader;
    let mut header = [0u8; 512];
    let mut files = 0usize;
    let mut total = 0u64;
    let mut long_name: Option<String> = None;
    let mut long_link: Option<String> = None;
    loop {
        if reader.read_exact(&mut header).is_err() || header.iter().all(|b| *b == 0) {
            break;
        }
        let size = octal(&header[124..136]);
        let kind = header[156];
        let padded = size.div_ceil(512) * 512;
        total += size;
        ensure!(total <= MAX_IMAGE_BYTES, "the image is larger than {} GB", MAX_IMAGE_BYTES >> 30);
        let mut body = Vec::new();
        if matches!(kind, b'L' | b'K' | b'x' | b'g') {
            (&mut reader).take(padded).read_to_end(&mut body)?;
            body.truncate(size as usize);
            match kind {
                b'L' => long_name = Some(text(&body)),
                b'K' => long_link = Some(text(&body)),
                b'x' => {
                    for record in String::from_utf8_lossy(&body).lines() {
                        if let Some((_, kv)) = record.split_once(' ') {
                            if let Some(path) = kv.strip_prefix("path=") {
                                long_name = Some(path.to_string());
                            } else if let Some(link) = kv.strip_prefix("linkpath=") {
                                long_link = Some(link.to_string());
                            }
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let name = long_name.take().unwrap_or_else(|| {
            let prefix = text(&header[345..500]);
            let name = text(&header[0..100]);
            if &header[257..262] == b"ustar" && !prefix.is_empty() { format!("{prefix}/{name}") } else { name }
        });
        let link = long_link.take().unwrap_or_else(|| text(&header[157..257]));
        let mode = octal(&header[100..108]) as u32;
        let Some(relative) = clean(&name) else {
            std::io::copy(&mut (&mut reader).take(padded), &mut std::io::sink())?;
            continue;
        };
        let destination = target.join(&relative);
        no_links_above(target, &relative)?;
        match kind {
            b'5' => std::fs::create_dir_all(&destination)?,
            b'0' | 0 | b'7' => {
                if let Some(parent) = destination.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let _ = std::fs::remove_file(&destination);
                let mut file = std::fs::File::create(&destination)?;
                std::io::copy(&mut (&mut reader).take(size), &mut file)?;
                std::io::copy(&mut (&mut reader).take(padded - size), &mut std::io::sink())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&destination, std::fs::Permissions::from_mode(mode & 0o755))?;
                }
                let _ = mode;
                files += 1;
                continue;
            }
            b'2' => {
                if let Some(parent) = destination.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let _ = std::fs::remove_file(&destination);
                #[cfg(unix)]
                std::os::unix::fs::symlink(&link, &destination)?;
            }
            b'1' => {
                if let Some(source) = clean(&link) {
                    no_links_above(target, &source)?;
                    if target.join(&source).is_file() {
                        if let Some(parent) = destination.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        std::fs::copy(target.join(&source), &destination)?;
                        files += 1;
                    }
                }
            }
            _ => {}
        }
        std::io::copy(&mut (&mut reader).take(padded), &mut std::io::sink())?;
    }
    Ok(files)
}

/// Installs a rootfs tarball as the sandbox's image, replacing the previous one.
pub fn import_image(workspace: &Path, archive: &Path) -> Result<usize> {
    let env = Environment::for_workspace(workspace)?;
    let staging = env.root.join("image.new");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)?;
    let mut file = std::fs::File::open(archive).with_context(|| format!("cannot read {}", archive.display()))?;
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic)?;
    let file = std::fs::File::open(archive)?;
    let files = if magic == [0x1f, 0x8b] {
        extract_tar(extras::flate::read::MultiGzDecoder::new(std::io::BufReader::new(file)), &staging)
    } else {
        extract_tar(std::io::BufReader::new(file), &staging)
    };
    let files = match files {
        Ok(files) => files,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
    };
    ensure!(
        staging.join("usr").is_dir() || staging.join("bin").exists(),
        "the archive is not a Linux root file system (it has no /usr)"
    );
    // Mount points the sandbox binds network settings onto.
    std::fs::create_dir_all(staging.join("etc/ssl/certs"))?;
    if std::fs::symlink_metadata(staging.join("etc/resolv.conf")).is_err() {
        std::fs::write(staging.join("etc/resolv.conf"), b"")?;
    }
    env.remove_image()?;
    std::fs::rename(&staging, env.root.join("image"))?;
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(out: &mut Vec<u8>, name: &str, kind: u8, body: &[u8], link: &str) {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..107].copy_from_slice(b"0000755");
        header[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
        header[156] = kind;
        header[157..157 + link.len()].copy_from_slice(link.as_bytes());
        header[257..262].copy_from_slice(b"ustar");
        out.extend_from_slice(&header);
        out.extend_from_slice(body);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }

    #[test]
    fn tarballs_extract_safely() {
        let mut tar = Vec::new();
        entry(&mut tar, "./usr/", b'5', b"", "");
        entry(&mut tar, "./usr/bin/hello", b'0', b"#!/bin/sh\necho hi\n", "");
        entry(&mut tar, "../escape", b'0', b"bad", "");
        entry(&mut tar, "/etc/passwd", b'0', b"root", "");
        #[cfg(unix)]
        entry(&mut tar, "usr/out", b'2', b"", "/tmp");
        entry(&mut tar, "usr/same", b'1', b"", "usr/bin/hello");
        tar.extend_from_slice(&[0u8; 1024]);
        let dir = extras::tmp::tempdir().unwrap();
        let files = extract_tar(tar.as_slice(), dir.path()).unwrap();
        assert_eq!(std::fs::read_to_string(dir.path().join("usr/bin/hello")).unwrap(), "#!/bin/sh\necho hi\n");
        assert!(!dir.path().parent().unwrap().join("escape").exists());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("etc/passwd")).unwrap(),
            "root",
            "absolute paths land inside the image"
        );
        assert!(dir.path().join("usr/same").is_file());
        assert_eq!(files, 3);
        #[cfg(unix)]
        {
            // A later file may not be written through the link.
            let mut evil = Vec::new();
            entry(&mut evil, "usr/out/owned", b'0', b"x", "");
            evil.extend_from_slice(&[0u8; 1024]);
            assert!(extract_tar(evil.as_slice(), dir.path()).is_err());
        }
    }

    #[test]
    fn storage_has_a_quota() {
        let dir = extras::tmp::tempdir().unwrap();
        let env = Environment::for_workspace(dir.path()).unwrap();
        assert!(env.image.is_none());
        std::fs::write(env.outputs.join("report.txt"), vec![b'x'; 4096]).unwrap();
        assert_eq!(env.usage(), 4096);
        env.set_quota(256 << 20).unwrap();
        assert!(Environment::for_workspace(dir.path()).unwrap().check_quota().is_ok());
        env.clear_outputs().unwrap();
        assert_eq!(env.usage(), 0);
        assert!(env.describe().contains("/outputs"));
    }
}
