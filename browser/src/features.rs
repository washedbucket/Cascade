//! The browser's feature switches. Inside Cascade the harness installs a check that reads the user's settings; on its
//! own the browser blocks ads and trackers and leaves AI and developer tools off.

use std::path::Path;
use std::sync::OnceLock;

/// A check of whether a feature such as `browser.blocker`, `browser.ai` or `browser.devtools` is on.
pub type Check = fn(&Path, &str) -> bool;

static CHECK: OnceLock<Check> = OnceLock::new();

/// Installs the feature check. Only the first call counts; later ones return `false`.
pub fn install(check: Check) -> bool {
    CHECK.set(check).is_ok()
}

/// Whether a feature is on in `workspace`.
pub fn enabled(workspace: &Path, feature: &str) -> bool {
    match CHECK.get() {
        Some(check) => check(workspace, feature),
        None => feature == "browser.blocker",
    }
}
