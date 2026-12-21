//! The network policy, DNS, firewall, fetching and search live in `extras`, so SE and the browser use the
//! same rules. This module adds what only the harness knows: the policy mode recorded in its settings.

pub use netwrd::*;

use anyhow::Result;
use std::path::Path;

/// Sets the mode and the domain list, saves the policy and records the mode in the workspace settings.
pub fn update(workspace: &Path, mode: Mode, domains: Vec<String>) -> Result<Policy> {
    let policy = netwrd::update(workspace, mode, domains)?;
    let mut config = crate::config::load(workspace)?;
    config.network = mode.into();
    crate::config::save(workspace, &config)?;
    Ok(policy)
}
