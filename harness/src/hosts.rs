//! Connects the separately licensed crates to the harness: SE gets Cascade's models, prompt-injection
//! guard and feature switches, and the browser gets the feature switches. Every program that links the harness calls
//! [`install`] once at start.

use anyhow::Result;
use se::host::{Host, Reply, Trust};
use std::path::Path;

struct Cascade;

impl Host for Cascade {
    fn feature_enabled(&self, workspace: &Path, feature: &str) -> bool {
        crate::features::enabled(workspace, feature)
    }

    fn require_feature(&self, workspace: &Path, feature: &str) -> Result<()> {
        crate::features::require(workspace, feature)
    }

    fn default_model(&self, workspace: &Path) -> Result<String> {
        crate::model::adapter::default_reference(workspace)
    }

    fn complete<'a>(
        &'a self,
        workspace: &'a Path,
        model: &'a str,
        system: &'a str,
        prompt: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(crate::model::adapter::complete(workspace, model, system, prompt))
    }

    fn complete_with_images<'a>(
        &'a self,
        workspace: &'a Path,
        model: &'a str,
        system: &'a str,
        prompt: &'a str,
        images: Vec<(String, Vec<u8>)>,
    ) -> Reply<'a, String> {
        Box::pin(async move {
            crate::model::adapter::complete_with_images(workspace, model, system, prompt, images)
                .await
                .map(|(text, _)| text)
        })
    }

    fn wrap_untrusted(&self, text: &str, trust: Trust, source: &str) -> String {
        let trust = match trust {
            Trust::Web => crate::security::guard::Trust::Web,
            Trust::External => crate::security::guard::Trust::External,
        };
        crate::security::guard::wrap(text, trust, source)
    }
}

/// Installs the harness as SE's host and as the browser's feature check. Calling it again does nothing.
pub fn install() {
    se::host::install(Box::new(Cascade));
    cascade_browser::features::install(crate::features::enabled);
}
