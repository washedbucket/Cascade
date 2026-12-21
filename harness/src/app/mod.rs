//! The `cascade status` and `cascade doctor` commands: what Cascade sees of the workspace, the hardware and the
//! sandbox, and what needs fixing.

use anyhow::Result;
use std::path::Path;

pub async fn status(workspace: &Path) -> Result<()> {
    let cfg = crate::config::load(workspace)?;
    let hw = crate::hardware::detect();
    let sessions = crate::session::list(workspace)?.len();
    let backend = crate::security::Sandbox::backend();
    println!("Cascade {}", env!("CARGO_PKG_VERSION"));
    println!("workspace={}", workspace.display());
    println!("cpu_threads={}", hw.cpu_threads);
    println!("ram_bytes={}", hw.ram_bytes);
    println!("ram_available_bytes={}", hw.ram_available_bytes);
    println!("gpu={}", hw.gpu.as_ref().map(|x| x.name.as_str()).unwrap_or("none"));
    println!("vram_bytes={}", hw.gpu.as_ref().map(|x| x.vram_bytes).unwrap_or(0));
    println!("vram_available_bytes={}", hw.gpu.as_ref().map(|x| x.vram_free_bytes).unwrap_or(0));
    println!("model={}", cfg.model.as_deref().unwrap_or("none"));
    println!("mode={}", cfg.mode);
    println!("sessions={sessions}");
    println!("sandbox={backend:?}");
    Ok(())
}

pub async fn doctor(workspace: &Path) -> Result<()> {
    let hw = crate::hardware::detect();
    println!("workspace={}", workspace.exists());
    println!("config={}", crate::config::config_path(workspace).exists());
    println!("ram_gb={:.1}", hw.ram_bytes as f64 / 1_073_741_824.0);
    println!("ram_available_gb={:.1}", hw.ram_available_bytes as f64 / 1_073_741_824.0);
    println!("gpu={}", hw.gpu.as_ref().map(|x| x.name.as_str()).unwrap_or("none"));
    println!("sandbox={:?}", crate::security::Sandbox::backend());
    println!("network_default=deny");
    println!("native_runtime=rust");
    Ok(())
}
