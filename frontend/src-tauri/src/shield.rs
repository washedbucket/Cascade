//! Re-exports the content blocker for the desktop app: `blocker` decides per request and `cosmetic` gives the element-hiding CSS. Both live in `browser/src/shield.rs`, so the desktop browser and the agent's headless browser share them.

pub use cascade_cli::browser_shield::{cosmetic_responder as cosmetic, request_blocker as blocker};
