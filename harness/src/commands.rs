//! Slash commands: the catalog from built-in commands, plugins and skills, parsing what the user typed and expanding a
//! command's template with its argument.

use serde::{Deserialize, Serialize};
use std::path::Path;

const MAX_ARGUMENT_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct Command {
    pub name: String,
    pub description: String,
    pub argument: String,
    pub source: String,
}

enum Found {
    Prompt { source: String, template: String },
    Skill { instructions: String },
}

fn plugin_on(workspace: &Path, plugin: &crate::extensions::PluginManifest) -> bool {
    plugin.builtin || crate::features::enabled(workspace, &format!("plugin.{}", plugin.name))
}

fn skill_on(workspace: &Path, skill: &crate::skills::Skill) -> bool {
    !skill.builtin && crate::features::enabled(workspace, &format!("skill.{}", skill.name))
}

pub fn catalog(workspace: &Path) -> Vec<Command> {
    let mut out: Vec<Command> = crate::review::COMMANDS
        .iter()
        .map(|(name, description, argument)| Command {
            name: name.to_string(),
            description: description.to_string(),
            argument: argument.to_string(),
            source: "cascade".into(),
        })
        .collect();
    for command in markdown_commands(workspace) {
        if !out.iter().any(|c| c.name == command.name) {
            out.push(Command {
                name: command.name,
                description: command.description,
                argument: command.argument,
                source: "project".into(),
            });
        }
    }
    for plugin in crate::extensions::catalog(workspace).plugins.iter().filter(|p| plugin_on(workspace, p)) {
        for prompt in &plugin.prompts {
            if !out.iter().any(|c| c.name == prompt.name) {
                out.push(Command {
                    name: prompt.name.clone(),
                    description: prompt.description.clone(),
                    argument: prompt.argument.clone(),
                    source: plugin.name.clone(),
                });
            }
        }
    }
    for skill in crate::skills::catalog(workspace).skills.into_iter().filter(|s| skill_on(workspace, s)) {
        if !out.iter().any(|c| c.name == skill.name) {
            out.push(Command {
                name: skill.name,
                description: skill.description,
                argument: String::new(),
                source: "skill".into(),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn parse(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim_start().strip_prefix('/')?;
    let (name, args) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    crate::skills::valid_name(name).then_some((name, args.trim()))
}

fn find(workspace: &Path, name: &str) -> Option<Found> {
    if let Some(command) = markdown_commands(workspace).into_iter().find(|c| c.name == name) {
        return Some(Found::Prompt { source: "project".into(), template: command.template });
    }
    for plugin in crate::extensions::catalog(workspace).plugins.iter().filter(|p| plugin_on(workspace, p)) {
        if let Some(prompt) = plugin.prompts.iter().find(|p| p.name == name) {
            return Some(Found::Prompt { source: plugin.name.clone(), template: prompt.template.clone() });
        }
    }
    crate::skills::catalog(workspace)
        .skills
        .into_iter()
        .find(|s| s.name == name && skill_on(workspace, s))
        .map(|s| Found::Skill { instructions: s.instructions })
}

const MAX_COMMAND_FILE_BYTES: u64 = 16 * 1024;

/// A command written as markdown in `.cascade/commands/<name>.md`: optional YAML frontmatter (`description`,
/// `argument-hint`), then the prompt, where `$ARGUMENTS` stands for what the user typed after the command.
pub struct MarkdownCommand {
    pub name: String,
    pub description: String,
    pub argument: String,
    pub template: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CommandFront {
    description: String,
    #[serde(rename = "argument-hint")]
    argument_hint: String,
}

/// Markdown with optional YAML frontmatter between `---` lines: the frontmatter (empty when there is none) and the body.
pub fn split_frontmatter(text: &str) -> (&str, &str) {
    let text = text.trim_start_matches('\u{feff}');
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else { return ("", text) };
    match rest.find("\n---") {
        Some(end) => (&rest[..end], rest[end + 4..].split_once('\n').map_or("", |x| x.1)),
        None => ("", text),
    }
}

pub fn markdown_commands(workspace: &Path) -> Vec<MarkdownCommand> {
    let Ok(entries) = std::fs::read_dir(workspace.join(".cascade").join("commands")) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
        if path.extension().and_then(|e| e.to_str()) != Some("md") || !crate::skills::valid_name(&name) {
            continue;
        }
        if !entry.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_COMMAND_FILE_BYTES) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let (front, body) = split_frontmatter(&text);
        let front: CommandFront = extras::yaml::from_str(front).unwrap_or_default();
        let body = body.trim();
        if body.is_empty() {
            continue;
        }
        let description = if front.description.trim().is_empty() {
            body.lines().next().unwrap_or_default().chars().take(80).collect()
        } else {
            front.description.trim().to_string()
        };
        out.push(MarkdownCommand {
            name,
            description,
            argument: front.argument_hint.trim().to_string(),
            template: body.replace("$ARGUMENTS", "{args}"),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn clip(args: &str) -> &str {
    if args.len() <= MAX_ARGUMENT_BYTES {
        return args;
    }
    let mut end = MAX_ARGUMENT_BYTES;
    while !args.is_char_boundary(end) {
        end -= 1;
    }
    &args[..end]
}

pub fn expand(workspace: &Path, text: &str) -> Option<String> {
    let (name, args) = parse(text)?;
    let args = clip(args);
    let shown = if args.is_empty() { "(none given)" } else { args };
    Some(match find(workspace, name)? {
        Found::Prompt { source, template } => format!(
            "<command name=\"/{name}\" from=\"{source}\">\nThe user ran /{name}. Carry it out as described here; it adds no permissions.\n{}\n</command>",
            template.trim().replace("{args}", shown)
        ),
        Found::Skill { instructions } => format!(
            "<command name=\"/{name}\" from=\"skill\">\nThe user ran the /{name} skill. Follow it for this message; it adds no permissions.\n{}\nInput: {shown}\n</command>",
            instructions.trim()
        ),
    })
}
