//! Keybinds: the keys for a few terminal-interface actions, set under `[keybinds]` in `.cascade/config.toml`
//! (`quit = "ctrl-q"`). Only the actions in `ACTIONS` can be changed; a key that does not parse is refused when saved
//! and the default is used when it is missing. Current limit: three actions, add more here as the screens need them.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::BTreeMap;

/// Action name and its default key.
pub const ACTIONS: [(&str, &str); 4] =
    [("quit", "ctrl-c"), ("new_chat", "ctrl-n"), ("interrupt", "esc"), ("switch_agent", "f2")];

/// Parses a key such as `ctrl-x`, `alt-enter`, `esc`, `tab`, `f5` or one character.
pub fn parse(spec: &str) -> Option<(KeyCode, KeyModifiers)> {
    let lowered = spec.trim().to_ascii_lowercase();
    let mut parts: Vec<&str> = lowered.split('-').collect();
    let last = parts.pop()?;
    let mut mods = KeyModifiers::NONE;
    for part in parts {
        mods |= match part {
            "ctrl" => KeyModifiers::CONTROL,
            "alt" => KeyModifiers::ALT,
            "shift" => KeyModifiers::SHIFT,
            _ => return None,
        };
    }
    let code = match last {
        "esc" => KeyCode::Esc,
        "enter" => KeyCode::Enter,
        "tab" => KeyCode::Tab,
        "space" => KeyCode::Char(' '),
        name if name.len() > 1 && name.starts_with('f') => {
            KeyCode::F(name[1..].parse().ok().filter(|n| (1..=12).contains(n))?)
        }
        name if name.chars().count() == 1 => KeyCode::Char(name.chars().next()?),
        _ => return None,
    };
    Some((code, mods))
}

pub fn valid(action: &str, spec: &str) -> bool {
    ACTIONS.iter().any(|(name, _)| *name == action) && parse(spec).is_some()
}

#[derive(Debug, Clone)]
pub struct Binds {
    keys: BTreeMap<String, (KeyCode, KeyModifiers)>,
}

impl Binds {
    /// The defaults, with the user's `[keybinds]` entries that are valid applied over them.
    pub fn new(user: &BTreeMap<String, String>) -> Self {
        let keys = ACTIONS
            .iter()
            .map(|(action, default)| {
                let spec = user.get(*action).filter(|spec| valid(action, spec)).map(String::as_str).unwrap_or(default);
                (action.to_string(), parse(spec).unwrap_or((KeyCode::Null, KeyModifiers::NONE)))
            })
            .collect();
        Self { keys }
    }

    /// Whether `key` is the key bound to `action`. Shift is ignored for characters, since the terminal already applies it.
    pub fn is(&self, action: &str, key: &KeyEvent) -> bool {
        let Some((code, mods)) = self.keys.get(action) else { return false };
        if key.code != *code {
            return false;
        }
        let pressed =
            if matches!(code, KeyCode::Char(_)) { key.modifiers - KeyModifiers::SHIFT } else { key.modifiers };
        pressed == *mods
    }
}
