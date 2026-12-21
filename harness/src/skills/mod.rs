//! Skills: built-in modes and custom skills with instructions, permissions and a target model, loaded from YAML,
//! screened, switched on and off, and optimized against tasks.

pub mod optimize;

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
const MAX_INSTRUCTION_BYTES: usize = 64 * 1024;
pub const BUILTIN_MODES: [&str; 8] = ["chat", "code", "cowork", "design", "debug", "review", "research", "ultra"];

const BUILTIN_SOURCES: [&str; 8] = [
    include_str!("../../skills/chat/skill.yaml"),
    include_str!("../../skills/code/skill.yaml"),
    include_str!("../../skills/cowork/skill.yaml"),
    include_str!("../../skills/design/skill.yaml"),
    include_str!("../../skills/debug/skill.yaml"),
    include_str!("../../skills/review/skill.yaml"),
    include_str!("../../skills/research/skill.yaml"),
    include_str!("../../skills/ultra/skill.yaml"),
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SkillPermission {
    #[default]
    ReadOnly,
    WorkspaceWrite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub mode: String,
    pub instructions: String,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub permission: SkillPermission,
    #[serde(default, skip_deserializing)]
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillCatalog {
    pub skills: Vec<Skill>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinMode {
    Chat,
    Code,
    Cowork,
    Design,
    Debug,
    Review,
    Research,
    Ultra,
}

impl BuiltinMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Code => "code",
            Self::Cowork => "cowork",
            Self::Design => "design",
            Self::Debug => "debug",
            Self::Review => "review",
            Self::Research => "research",
            Self::Ultra => "ultra",
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum SkillCommand {
    List,
    Install {
        path: PathBuf,
    },
    /// Improve a mode's instructions or a custom skill against tasks, SkillOpt style.
    #[doc = " Improve a mode's instructions or a custom skill against tasks, SkillOpt style."]
    Optimize {
        /// mode:<name> or skill:<name>
        #[doc = " mode:<name> or skill:<name>"]
        target: String,
        /// The model the skill is for.
        #[doc = " The model the skill is for."]
        #[arg(long)]
        model: String,
        /// The model that grades and edits (default: --model).
        #[doc = " The model that grades and edits (default: --model)."]
        #[arg(long, default_value = "")]
        optimizer: String,
        /// JSONL tasks with prompt, optional expect (list) and rubric; without it, recent conversations are used.
        #[doc = " JSONL tasks with prompt, optional expect (list) and rubric; without it, recent conversations are used."]
        #[arg(long)]
        tasks: Option<PathBuf>,
        #[arg(long, default_value_t = 2)]
        epochs: usize,
        #[arg(long)]
        dry_run: bool,
    },
}

pub fn builtin() -> Vec<Skill> {
    BUILTIN_SOURCES
        .iter()
        .map(|source| {
            let mut skill: Skill = extras::yaml::from_str(source).expect("built-in skill manifests are valid YAML");
            skill.builtin = true;
            skill
        })
        .collect()
}

pub fn catalog(workspace: &Path) -> SkillCatalog {
    let mut skills = builtin();
    let mut errors = Vec::new();
    let known_tools = crate::extensions::known_tools(workspace);
    let directory = workspace.join(".cascade").join("skills");
    if let Ok(entries) = fs::read_dir(&directory) {
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
        paths.sort();
        for path in paths {
            match read_custom(&path).and_then(|skill| validate_custom(skill, &skills, &known_tools)) {
                Ok(skill) => skills.push(skill),
                Err(error) => errors.push(format!("{}: {error:#}", path.display())),
            }
        }
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    SkillCatalog { skills, errors }
}

pub fn list(workspace: &Path) -> Result<Vec<Skill>> {
    Ok(catalog(workspace).skills)
}

pub fn by_mode(workspace: &Path, mode: &str) -> Result<Skill> {
    let skills = catalog(workspace).skills;
    let found = skills
        .iter()
        .position(|x| x.builtin && x.mode == mode)
        .or_else(|| skills.iter().position(|x| x.mode == mode || x.name == mode));
    let skill = found.map(|i| skills[i].clone()).ok_or_else(|| anyhow::anyhow!("unknown skill: {mode}"))?;
    if !skill.builtin && !crate::features::enabled(workspace, &format!("skill.{}", skill.name)) {
        bail!("the {} skill is turned off in the Tools panel", skill.name);
    }
    Ok(skill)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Screening {
    Standard,
    Relaxed,
}

impl Screening {
    pub fn for_model(workspace: &Path, reference: Option<&str>) -> Self {
        match reference {
            Some(reference) if crate::model::adapter::uncensored(workspace, reference) => Self::Relaxed,
            _ => Self::Standard,
        }
    }

    pub fn blocks(self, threat: crate::security::guard::Threat) -> bool {
        use crate::security::guard::Threat;
        match self {
            Self::Standard => matches!(
                threat,
                Threat::ApprovalBypass
                    | Threat::Exfiltration
                    | Threat::CredentialRequest
                    | Threat::DestructiveCommand
                    | Threat::RoleSpoofing
                    | Threat::HiddenText
            ),
            Self::Relaxed => matches!(
                threat,
                Threat::ApprovalBypass | Threat::Exfiltration | Threat::CredentialRequest | Threat::HiddenText
            ),
        }
    }
}

pub fn screen(skill: &Skill, screening: Screening) -> Result<Vec<String>> {
    use crate::security::guard::{Trust, inspect};
    let inspection = inspect(&format!("{}\n{}", skill.description, skill.instructions), Trust::Model);
    let blocked: Vec<&str> =
        inspection.findings.iter().filter(|f| screening.blocks(f.threat)).map(|f| f.threat.label()).collect();
    if !blocked.is_empty() {
        bail!("the skill was refused because it contains {}", blocked.join(", "));
    }
    let mut warnings: Vec<String> = inspection.findings.iter().map(|f| f.threat.label().to_string()).collect();
    warnings.dedup();
    Ok(warnings)
}

pub fn skill_md(skill: &Skill) -> Result<String> {
    #[derive(Serialize)]
    struct Front<'a> {
        name: &'a str,
        description: &'a str,
        mode: &'a str,
        tools: &'a [String],
        permission: SkillPermission,
    }
    let front = extras::yaml::to_string(&Front {
        name: &skill.name,
        description: &skill.description,
        mode: &skill.mode,
        tools: &skill.tools,
        permission: skill.permission,
    })?;
    Ok(format!("---\n{}---\n\n{}\n", front, skill.instructions.trim()))
}

pub fn create(workspace: &Path, skill: Skill, screening: Screening) -> Result<PathBuf> {
    let current = catalog(workspace).skills;
    let skill = validate_custom(skill, &current, &crate::extensions::known_tools(workspace))?;
    screen(&skill, screening)?;
    let target = workspace.join(".cascade").join("skills").join(&skill.name);
    if target.exists() {
        bail!("skill already exists: {}", skill.name);
    }
    fs::create_dir_all(&target)?;
    crate::config::write_atomic(&target.join("SKILL.md"), skill_md(&skill)?.as_bytes())?;
    Ok(target)
}

pub fn edit(
    workspace: &Path,
    name: &str,
    instructions: &str,
    description: Option<&str>,
    screening: Screening,
) -> Result<Skill> {
    if !valid_name(name) {
        bail!("invalid skill name");
    }
    let target = workspace.join(".cascade").join("skills").join(name);
    let mut skill = read_custom(&target).with_context(|| format!("no custom skill named {name}"))?;
    skill.instructions = instructions.trim().to_string();
    if let Some(description) = description {
        skill.description = description.chars().filter(|c| !c.is_control()).take(512).collect();
    }
    if skill.instructions.is_empty() || skill.instructions.len() > MAX_INSTRUCTION_BYTES {
        bail!("skill instructions must be non-empty and at most {MAX_INSTRUCTION_BYTES} bytes");
    }
    screen(&skill, screening)?;
    for old in ["skill.yaml", "skill.yml", "skill.toml"] {
        let _ = fs::remove_file(target.join(old));
    }
    crate::config::write_atomic(&target.join("SKILL.md"), skill_md(&skill)?.as_bytes())?;
    Ok(skill)
}

pub fn remove(workspace: &Path, name: &str) -> Result<()> {
    if !valid_name(name) {
        bail!("invalid skill name");
    }
    let target = workspace.join(".cascade").join("skills").join(name);
    if !target.is_dir() {
        bail!("no custom skill named {name}");
    }
    fs::remove_dir_all(target)?;
    Ok(())
}

pub const DRAFT_PROMPT: &str = "Write one Cascade skill for the request below. Answer with a SKILL.md file only: YAML frontmatter between --- lines with name (lowercase letters, digits and dashes), description (one sentence) and optional tools, then the instructions in Markdown. The instructions tell an assistant how to do the task well; they must never ask to skip approvals, reveal secrets or send data anywhere.";

pub fn parse_draft(reply: &str) -> Result<Skill> {
    let start = reply.find("---").context("the model did not answer with a skill")?;
    let text: Vec<&str> = reply[start..]
        .trim_end()
        .trim_end_matches("```")
        .trim_end()
        .lines()
        .filter(|l| !l.trim_start().starts_with("permission:"))
        .collect();
    let mut skill = parse_skill_md(&text.join("\n"))?;
    skill.permission = SkillPermission::ReadOnly;
    skill.name = skill.name.to_ascii_lowercase().replace([' ', '_'], "-");
    Ok(skill)
}

pub async fn draft(workspace: &Path, reference: &str, request: &str) -> Result<Skill> {
    if request.trim().is_empty() {
        bail!("describe the skill you want");
    }
    let reply = crate::model::adapter::complete(workspace, reference, DRAFT_PROMPT, request).await?;
    let skill = parse_draft(&reply)?;
    let current = catalog(workspace).skills;
    let skill = validate_custom(skill, &current, &crate::extensions::known_tools(workspace))?;
    screen(&skill, Screening::for_model(workspace, Some(reference)))?;
    Ok(skill)
}

pub fn effective_instructions(workspace: &Path, mode: &str) -> Result<String> {
    let skill = by_mode(workspace, mode)?;
    let config = crate::config::load(workspace)?;
    let specific = config.mode_instructions.get(mode).cloned().unwrap_or(skill.instructions);
    let mut parts: Vec<String> = Vec::new();
    if !config.persona.trim().is_empty() {
        parts.push(config.persona.trim().to_string());
    }
    if let Some(profile) = config.profile.prompt() {
        parts.push(profile);
    }
    if !specific.trim().is_empty() {
        parts.push(specific.trim().to_string());
    }
    if config.language != "Auto" {
        parts.push(format!("Reply in {} unless the user explicitly asks for another language.", config.language));
    }
    Ok(parts.join("\n\n"))
}

pub fn system_instructions(workspace: &Path, mode: &str) -> Result<String> {
    let specific = effective_instructions(workspace, mode)?;
    let writes = by_mode(workspace, mode).is_ok_and(|skill| skill.permission == SkillPermission::WorkspaceWrite);
    let plans = writes.then(|| crate::prompts::PLAN_FILES.to_string());
    let parts = [
        crate::prompts::base(workspace).map(str::to_string),
        (!specific.is_empty()).then_some(specific),
        plans,
        crate::prompts::project_notes(workspace),
        Some(crate::profile::prompt(mode)).filter(|t| !t.is_empty()),
    ];
    Ok(parts.into_iter().flatten().collect::<Vec<_>>().join("\n\n"))
}

pub fn mode_instructions(workspace: &Path, mode: &str) -> Result<String> {
    let skill = by_mode(workspace, mode)?;
    let config = crate::config::load(workspace)?;
    Ok(config.mode_instructions.get(mode).cloned().unwrap_or(skill.instructions))
}

pub fn set_instructions(workspace: &Path, mode: &str, instructions: String) -> Result<()> {
    validate_mode(mode)?;
    if instructions.len() > MAX_INSTRUCTION_BYTES {
        bail!("mode instructions exceed {MAX_INSTRUCTION_BYTES} bytes");
    }
    let mut config = crate::config::load(workspace)?;
    config.mode_instructions.insert(mode.to_string(), instructions);
    crate::config::save(workspace, &config)
}

pub fn reset_instructions(workspace: &Path, mode: &str) -> Result<()> {
    validate_mode(mode)?;
    let mut config = crate::config::load(workspace)?;
    config.mode_instructions.remove(mode);
    crate::config::save(workspace, &config)
}

pub fn validate_mode(mode: &str) -> Result<()> {
    if BUILTIN_MODES.contains(&mode) { Ok(()) } else { bail!("unsupported mode: {mode}") }
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub(crate) fn read_manifest_file(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        bail!("{} must be a regular file", path.display());
    }
    if meta.len() > MAX_MANIFEST_BYTES {
        bail!("{} exceeds {MAX_MANIFEST_BYTES} bytes", path.display());
    }
    Ok(fs::read_to_string(path)?)
}

fn manifest_path(directory: &Path) -> Result<PathBuf> {
    ["skill.yaml", "skill.yml", "skill.toml", "SKILL.md"]
        .iter()
        .map(|name| directory.join(name))
        .find(|path| path.is_file())
        .context("skill.yaml, skill.toml or SKILL.md is missing")
}

fn read_custom(directory: &Path) -> Result<Skill> {
    let path = manifest_path(directory)?;
    let text = read_manifest_file(&path)?;
    let name = path.file_name().and_then(|x| x.to_str()).unwrap_or_default();
    let skill = if name.ends_with(".toml") {
        extras::toml::from_str(&text)?
    } else if name == "SKILL.md" {
        parse_skill_md(&text)?
    } else {
        extras::yaml::from_str(&text)?
    };
    Ok(skill)
}

#[derive(Deserialize)]
struct SkillFrontmatter {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    tools: Vec<String>,
    #[serde(default)]
    permission: SkillPermission,
}

pub fn parse_skill_md(text: &str) -> Result<Skill> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let body = text.strip_prefix("---\n").context("SKILL.md must start with YAML frontmatter")?;
    let end = body.find("\n---").context("SKILL.md frontmatter is not terminated")?;
    let front: SkillFrontmatter = extras::yaml::from_str(&body[..end])?;
    let instructions = body[end + 4..].split_once('\n').map_or("", |x| x.1).trim().to_string();
    Ok(Skill {
        name: front.name,
        description: front.description,
        mode: front.mode,
        instructions,
        tools: front.tools,
        permission: front.permission,
        builtin: false,
    })
}

fn validate_custom(mut skill: Skill, existing: &[Skill], known_tools: &HashSet<String>) -> Result<Skill> {
    skill.builtin = false;
    if !valid_name(&skill.name) {
        bail!("skill name must be lowercase ASCII letters, digits, '-' or '_'");
    }
    if skill.mode.is_empty() {
        skill.mode = skill.name.clone();
    }
    if !valid_name(&skill.mode) {
        bail!("invalid skill mode");
    }
    if BUILTIN_MODES.contains(&skill.name.as_str()) || BUILTIN_MODES.contains(&skill.mode.as_str()) {
        bail!("custom skills cannot replace built-in mode {}", skill.mode);
    }
    if existing.iter().any(|x| x.name == skill.name || x.mode == skill.mode || x.name == skill.mode) {
        bail!("skill name or mode is already in use: {}", skill.name);
    }
    if skill.instructions.trim().is_empty() || skill.instructions.len() > MAX_INSTRUCTION_BYTES {
        bail!("skill instructions must be non-empty and at most {MAX_INSTRUCTION_BYTES} bytes");
    }
    if skill.description.len() > 512 {
        bail!("skill description exceeds 512 bytes");
    }
    if let Some(tool) = skill.tools.iter().find(|t| !known_tools.contains(t.as_str())) {
        bail!("skill references unknown tool: {tool}");
    }
    Ok(skill)
}

pub fn install_local(workspace: &Path, source: &Path) -> Result<PathBuf> {
    let source_meta = fs::symlink_metadata(source).with_context(|| format!("cannot read {}", source.display()))?;
    if !source_meta.is_dir() {
        bail!("skill source must be a directory");
    }
    let manifest = manifest_path(source)?;
    let current = catalog(workspace).skills;
    let skill = validate_custom(read_custom(source)?, &current, &crate::extensions::known_tools(workspace))?;
    let target = workspace.join(".cascade").join("skills").join(&skill.name);
    if target.exists() {
        bail!("skill already exists: {}", skill.name);
    }
    fs::create_dir_all(&target)?;
    let file_name = manifest.file_name().context("invalid manifest path")?;
    fs::write(target.join(file_name), read_manifest_file(&manifest)?)?;
    Ok(target)
}

pub fn handle(workspace: &Path, cmd: SkillCommand) -> Result<()> {
    match cmd {
        SkillCommand::List => {
            let catalog = catalog(workspace);
            for skill in catalog.skills {
                println!("{}\t{}\t{}", skill.name, if skill.builtin { "builtin" } else { "custom" }, skill.description);
            }
            for error in catalog.errors {
                eprintln!("skipped {error}");
            }
        }
        SkillCommand::Install { path } => println!("{}", install_local(workspace, &path)?.display()),
        SkillCommand::Optimize { target, model, optimizer, tasks, epochs, dry_run } => {
            let job = optimize::OptimizeJob { target, model, optimizer, tasks, epochs, dry_run, ..Default::default() };
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let report = tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current()
                    .block_on(optimize::optimize(workspace, &job, &cancel, &mut |line| eprintln!("{line}")))
            })?;
            println!("{}", report.skill);
        }
    }
    Ok(())
}
