//! What Ctrl-P offers: the actions people reach for, grouped, then every slash command and prompt command.

/// Section, label, command and the key that does the same.
const ACTIONS: &[(&str, &str, &str, &str)] = &[
    ("Suggested", "Switch model", "/models", ""),
    ("Suggested", "New session", "/new", "ctrl+n"),
    ("Suggested", "Switch session", "/sessions", ""),
    ("Suggested", "Switch agent (plan / build)", "/switch-agent", "tab"),
    ("Session", "Rename session", "/rename", ""),
    ("Session", "Export session", "/export", ""),
    ("Session", "Compact context", "/compact", ""),
    ("Session", "Clear messages", "/clear", ""),
    ("Session", "Show or hide thoughts", "/thoughts", "ctrl+t"),
    ("Session", "Show or hide sidebar", "/sidebar", "ctrl+b"),
    ("Agent", "Choose mode", "/mode", ""),
    ("Agent", "Change effort", "/effort", ""),
    ("Agent", "Change thinking", "/think-mode", ""),
    ("Agent", "Connect provider", "/api", ""),
    ("Agent", "Permissions", "/permissions", ""),
    ("Agent", "Network", "/network", ""),
    ("Agent", "Tools", "/tools", ""),
    ("Agent", "Skills and plugins", "/extensions", ""),
    ("System", "Settings", "/settings", ""),
    ("System", "Switch theme (dark / light)", "/theme", ""),
    ("System", "Status", "/status", ""),
    ("System", "Doctor", "/doctor", ""),
    ("System", "Running commands", "/jobs", ""),
    ("System", "Help", "/help", ""),
    ("System", "Home", "/home", "esc"),
    ("System", "Quit", "/exit", "ctrl+c"),
];

pub struct Entry {
    pub section: &'static str,
    pub label: String,
    pub command: String,
    pub key: &'static str,
}

/// The entries whose label or command holds `query`, in the order shown.
pub fn entries(query: &str, builtin: &[&str], prompts: &[String]) -> Vec<Entry> {
    let plain = |section: &'static str, command: &str| Entry {
        section,
        label: command.to_string(),
        command: command.to_string(),
        key: "",
    };
    let query = query.to_lowercase();
    ACTIONS
        .iter()
        .map(|&(section, label, command, key)| Entry {
            section,
            label: label.to_string(),
            command: command.to_string(),
            key,
        })
        .chain(builtin.iter().filter(|c| !ACTIONS.iter().any(|a| a.2 == **c)).map(|c| plain("Commands", c)))
        .chain(prompts.iter().map(|c| plain("Skills", c)))
        .filter(|e| e.label.to_lowercase().contains(&query) || e.command.contains(&query))
        .collect()
}
