//! Profiles live in `extras`, so Cascade Studio without AI reads them too. The harness adds the
//! `cascade profile` commands.

pub use extras::profile::*;

use anyhow::Result;
use std::path::PathBuf;

#[derive(Debug, clap::Subcommand)]
pub enum ProfileCommand {
    /// Create a profile folder with a sample profile.toml.
    #[doc = " Create a profile folder with a sample profile.toml."]
    Init {
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// Show which profile folders are in use and what they change.
    #[doc = " Show which profile folders are in use and what they change."]
    Show,
    /// Copy a bundled interface folder into the profile's stock/ folder as a reference.
    #[doc = " Copy a bundled interface folder into the profile's stock/ folder as a reference."]
    Export {
        source: PathBuf,
        #[arg(long, default_value = "desktop")]
        app: String,
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// List the feature ids profile.toml can set.
    #[doc = " List the feature ids profile.toml can set."]
    Features,
}

pub fn handle(command: ProfileCommand) -> Result<()> {
    match command {
        ProfileCommand::Init { path } => {
            let folder = path.unwrap_or_else(home);
            init(&folder)?;
            println!("Profile ready in {}", folder.display());
        }
        ProfileCommand::Show => {
            let list = folders();
            if list.is_empty() {
                println!("No profile folder. `cascade profile init` creates {}", home().display());
                return Ok(());
            }
            for f in &list {
                println!("folder: {}", f.display());
            }
            let m = manifest();
            println!("name: {}  version: {}", m.name, m.version);
            for (id, on) in &m.features {
                println!("feature {id} = {on}");
            }
            println!("system prompt: {} chars, {} mode prompts", m.prompt.system.len(), m.prompt.modes.len());
            for app in ["desktop", "studio"] {
                println!("{app} mods: {}", mods(app).len());
            }
        }
        ProfileCommand::Export { source, app, path } => {
            let folder = path.unwrap_or_else(home);
            init(&folder)?;
            let n = export(&source, &folder, &app)?;
            println!(
                "Copied {n} files into {}; copy the ones you change into {}",
                folder.join("stock").join(&app).display(),
                folder.join("ui").join(&app).display()
            );
        }
        ProfileCommand::Features => {
            for f in crate::features::list_all() {
                println!("{}  {}", f.0, f.1);
            }
        }
    }
    Ok(())
}
