//! The `cascade` command-line program: one subcommand per area of the harness (chat, models, training, search, web
//! index, remote servers, media and the rest).

use anyhow::Result;
use cascade_cli::{
    api, app, codegraph, config, engine, flow, model, network, security, session, skills, train, ui, vault, vision,
};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "cascade", version, about = "Cascade local-first native Rust AI runtime")]
struct Cli {
    #[arg(long, global = true, default_value = ".")]
    workspace: PathBuf,
    #[command(subcommand)]
    command: Option<Command>,
}

#[allow(clippy::large_enum_variant)]
#[derive(Subcommand, Debug)]
enum Command {
    Ui,
    /// The chat interface, or with -q one answer streamed to stdout.
    #[doc = " The chat interface, or with -q one answer streamed to stdout."]
    Chat {
        /// Ask this and print the answer, without the interface.
        #[doc = " Ask this and print the answer, without the interface."]
        #[arg(short = 'q', long)]
        query: Option<String>,
        /// Carry on from this chat.
        #[doc = " Carry on from this chat."]
        #[arg(long)]
        resume: Option<String>,
        /// Carry on from the latest chat.
        #[doc = " Carry on from the latest chat."]
        #[arg(short = 'c', long = "continue")]
        latest: bool,
        /// With -q: allow what the assistant asks to do (otherwise it is declined).
        #[doc = " With -q: allow what the assistant asks to do (otherwise it is declined)."]
        #[arg(long)]
        yes: bool,
        /// With -q: print JSON lines on stdout (text pieces, approval requests, then a done line with the answer).
        #[doc = " With -q: print JSON lines on stdout (text pieces, approval requests, then a done line with the answer)."]
        #[arg(long)]
        json: bool,
        /// Work mode: chat, code, cowork, design, research, debug, review or ultra. Saved, as in the TUI.
        #[doc = " Work mode: chat, code, cowork, design, research, debug, review or ultra. Saved, as in the TUI."]
        #[arg(long)]
        mode: Option<String>,
    },
    /// Show or set what the assistant may do without asking: manual, auto-accept-edits or plan.
    #[doc = " Show or set what the assistant may do without asking: manual, auto-accept-edits or plan."]
    Permissions {
        value: Option<String>,
    },
    /// Show or set the theme: dark or light.
    #[doc = " Show or set the theme: dark or light."]
    Theme {
        preset: Option<String>,
    },
    /// List the tools the assistant can be given.
    #[doc = " List the tools the assistant can be given."]
    Tools,
    /// List installed plugins and skills.
    #[doc = " List installed plugins and skills."]
    Extensions,
    /// A local HTTP API over Cascade's chats, with server-sent events (see `cascade_cli::serve`).
    #[doc = " A local HTTP API over Cascade's chats, with server-sent events (see `cascade_cli::serve`)."]
    #[command(name = "chat-api")]
    ChatApi {
        #[arg(long, default_value_t = cascade_cli::serve::DEFAULT_PORT)]
        port: u16,
    },
    Status,
    Doctor,
    Model {
        #[command(subcommand)]
        command: model::ModelCommand,
    },
    Session {
        #[command(subcommand)]
        command: session::SessionCommand,
    },
    Vault {
        #[command(subcommand)]
        command: vault::VaultCommand,
    },
    /// The local web index: crawl sites, search, compact, forget.
    #[doc = " The local web index: crawl sites, search, compact, forget."]
    Index {
        #[command(subcommand)]
        command: cascade_cli::crawl::IndexCommand,
    },
    /// Remote servers over SSH: scan, add (pinning the host key), run.
    #[doc = " Remote servers over SSH: scan, add (pinning the host key), run."]
    Remote {
        #[command(subcommand)]
        command: cascade_cli::remote::RemoteCommand,
    },
    Config,
    Sandbox {
        #[command(subcommand)]
        command: security::SandboxCommand,
    },
    Network {
        #[command(subcommand)]
        command: network::NetworkCommand,
    },
    Engine {
        #[command(subcommand)]
        command: engine::EngineCommand,
    },
    Api {
        #[command(subcommand)]
        command: api::ApiCommand,
    },
    /// Run as an Agent Client Protocol agent on stdin and stdout, for editors such as Zed.
    #[doc = " Run as an Agent Client Protocol agent on stdin and stdout, for editors such as Zed."]
    Acp,
    /// Helper agents that work in the background: start, steer, hear back.
    #[doc = " Helper agents that work in the background: start, steer, hear back."]
    Herd {
        #[command(subcommand)]
        command: cascade_cli::herd::HerdCommand,
    },
    /// Serve the OpenAI-compatible API without the app, until Ctrl-C.
    #[doc = " Serve the OpenAI-compatible API without the app, until Ctrl-C."]
    Serve {
        #[arg(long, default_value_t = cascade_cli::gateway::DEFAULT_PORT)]
        port: u16,
    },
    /// Serve the API over several GPUs: one engine each, requests kept on the GPU that has their prefix cached.
    #[doc = " Serve the API over several GPUs: one engine each, requests kept on the GPU that has their prefix cached."]
    Fleet {
        #[arg(long, default_value_t = cascade_cli::gateway::DEFAULT_PORT)]
        port: u16,
        /// `all`, or GPU indexes like `0,1,3`.
        #[doc = " `all`, or GPU indexes like `0,1,3`."]
        #[arg(long, default_value = "all")]
        gpus: String,
    },
    Skill {
        #[command(subcommand)]
        command: skills::SkillCommand,
    },
    Flow {
        #[command(subcommand)]
        command: flow::FlowCommand,
    },
    Vision {
        #[command(subcommand)]
        command: vision::VisionCommand,
    },
    /// Pictures from text on this computer: SD 1.x/2.x/XL, SD3/3.5 and FLUX.1.
    #[doc = " Pictures from text on this computer: SD 1.x/2.x/XL, SD3/3.5 and FLUX.1."]
    Image {
        #[command(subcommand)]
        command: cascade_cli::imagegen::ImageCommand,
    },
    /// Speech, voices, music and stems made on this computer.
    #[doc = " Speech, voices, music and stems made on this computer."]
    Audio {
        #[command(subcommand)]
        command: cascade_cli::audiogen::AudioCommand,
    },
    /// Run a coding agent (claude, codex, opencode, aider, qwen, goose) on any model Cascade runs or reaches.
    #[doc = " Run a coding agent (claude, codex, opencode, aider, qwen, goose) on any model Cascade runs or reaches."]
    Start {
        agent: String,
        // A model reference (`cascade model list`); Cascade's default model when left out.
        #[doc = " A model reference (`cascade model list`); Cascade's default model when left out."]
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value_t = cascade_cli::gateway::DEFAULT_PORT)]
        port: u16,
        #[doc = " Passed on to the agent."]
        #[arg(last = true)]
        args: Vec<String>,
    },
    Graph {
        #[command(subcommand)]
        command: codegraph::GraphCommand,
    },
    /// Rustclad: projects, SQL, the REST API and MCP over a Rustclad database (`cascade rustclad` lists the commands).
    #[doc = " Rustclad: projects, SQL, the REST API and MCP over a Rustclad database (`cascade rustclad` lists the commands)."]
    Rustclad {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// This project's memory outside the code: notes, the knowledge graph and the brief every chat starts with.
    #[doc = " This project's memory outside the code: notes, the knowledge graph and the brief every chat starts with."]
    Brain {
        #[command(subcommand)]
        command: cascade_cli::brain::BrainCommand,
    },
    /// Customise the installed apps without rebuilding them (archiso-style profile folder).
    #[doc = " Customise the installed apps without rebuilding them (archiso-style profile folder)."]
    Profile {
        #[command(subcommand)]
        command: cascade_cli::profile::ProfileCommand,
    },
    /// Photos taken around an object to a coloured 3D model (GLB) and its point cloud (PLY).
    #[doc = " Photos taken around an object to a coloured 3D model (GLB) and its point cloud (PLY)."]
    Photos3d(cascade_cli::photogrammetry::PhotosArgs),
    Train {
        #[command(subcommand)]
        command: train::agent::TrainCommand,
    },
    Agent {
        #[command(subcommand)]
        command: train::agent::AgentCommand,
    },
    Run {
        path: PathBuf,
        prompt: String,
        // Passed on to the agent.
        #[arg(long, default_value_t = 128)]
        tokens: usize,
        #[arg(long, default_value_t = 4096)]
        context: usize,
        #[arg(long, default_value_t = 0.7)]
        temperature: f32,
        #[arg(long, default_value_t = 40)]
        top_k: usize,
        #[arg(long, default_value_t = 0.95)]
        top_p: f32,
        #[arg(long, default_value_t = 1.1)]
        repeat_penalty: f32,
        #[arg(long, default_value_t = 0)]
        seed: u64,
        #[arg(long)]
        system: Option<String>,
        #[arg(long)]
        raw: bool,
        #[arg(long)]
        stats: bool,
        #[arg(long)]
        mmproj: Option<PathBuf>,
        #[arg(long = "image")]
        images: Vec<PathBuf>,
        #[arg(long = "video")]
        videos: Vec<PathBuf>,
        #[arg(long, default_value_t = 8)]
        frames: usize,
        #[arg(long, default_value_t = engine::local::DEFAULT_DRAFT)]
        draft: usize,
        #[doc = " A smaller model of the same family that drafts tokens for this one to check."]
        #[arg(long)]
        helper: Option<PathBuf>,
    },
    // A smaller model of the same family that drafts tokens for this one to check.
}

/// The command dispatch is one large future; a debug build overflows the 1 MB main-thread stack Windows gives, so it
/// runs on a thread with room to spare.
fn main() -> Result<()> {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(run()))?
        .join()
        .map_err(|_| anyhow::anyhow!("cascade stopped unexpectedly"))?
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let workspace = config::canonical_workspace(&cli.workspace)?;
    cascade_cli::hosts::install();
    cascade_cli::mods::activate(&workspace);
    match cli.command {
        None | Some(Command::Ui) => ui::run(workspace, None).await,
        Some(Command::ChatApi { port }) => cascade_cli::serve::run(workspace, port).await,
        Some(Command::Chat { query, resume, latest, yes, json, mode }) => {
            let resume = cascade_cli::ask::pick(&workspace, resume, latest)?;
            if let Some(mode) = mode {
                let mut cfg = config::load(&workspace)?;
                cfg.mode = mode.clone();
                config::apply_update(&workspace, cfg, false)?;
                // A resumed chat keeps its own mode, so it is changed too.
                if let Some(id) = &resume {
                    session::update(&workspace, id, |chat| chat.mode = mode)?;
                }
            }
            match query {
                Some(query) => cascade_cli::ask::run(&workspace, &query, resume, yes, json).await,
                None => ui::run(workspace, resume).await,
            }
        }
        Some(Command::Status) => app::status(&workspace).await,
        Some(Command::Acp) => cascade_cli::acp::serve(&workspace).await,
        Some(Command::Herd { command }) => cascade_cli::herd::handle(&workspace, command).await,
        Some(Command::Doctor) => app::doctor(&workspace).await,
        Some(Command::Config) => config::print_config(&workspace),
        Some(Command::Permissions { value }) => config::permissions(&workspace, value.as_deref()),
        Some(Command::Theme { preset }) => config::theme(&workspace, preset.as_deref()),
        Some(Command::Tools) => {
            cascade_cli::tools::native::print_catalog();
            Ok(())
        }
        Some(Command::Extensions) => {
            let catalog = cascade_cli::extensions::catalog(&workspace);
            for plugin in catalog.plugins {
                println!("plugin\t{}\t{}\t{}", plugin.name, plugin.version, plugin.description);
            }
            for error in catalog.errors {
                eprintln!("skipped: {error}");
            }
            println!("skills:");
            skills::handle(&workspace, skills::SkillCommand::List)
        }
        Some(Command::Model { command }) => model::handle(&workspace, command).await,
        Some(Command::Session { command }) => session::handle(&workspace, command).await,
        Some(Command::Vault { command }) => vault::handle(&workspace, command).await,
        Some(Command::Index { command }) => cascade_cli::crawl::handle(&workspace, command).await,
        Some(Command::Remote { command }) => cascade_cli::remote::handle(&workspace, command).await,
        Some(Command::Sandbox { command }) => security::handle(&workspace, command).await,
        Some(Command::Network { command }) => network::handle(&workspace, command).await,
        Some(Command::Engine { command }) => engine::handle(&workspace, command).await,
        Some(Command::Api { command }) => api::handle(&workspace, command).await,
        Some(Command::Serve { port }) => {
            cascade_cli::gateway::check_port(port)?;
            let key = cascade_cli::agents::key(&workspace)?;
            eprintln!("Cascade API on http://127.0.0.1:{port}/v1 (key {key}). Press Ctrl-C to stop.");
            // No one is there to approve a new app, so only apps holding a key that is already trusted are served.
            cascade_cli::gateway::serve(cascade_cli::gateway::Gateway::new(&workspace, port, None), async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await
        }
        Some(Command::Fleet { port, gpus }) => {
            cascade_cli::fleet::run(&workspace, &cascade_cli::fleet::gpus(&gpus)?, port).await
        }
        Some(Command::Skill { command }) => skills::handle(&workspace, command),
        Some(Command::Flow { command }) => flow::exec::handle(&workspace, command).await,
        Some(Command::Vision { command }) => vision::handle(command),
        Some(Command::Image { command }) => cascade_cli::imagegen::handle(&workspace, command),
        Some(Command::Audio { command }) => cascade_cli::audiogen::handle(&workspace, command),
        Some(Command::Start { agent, model, port, args }) => {
            std::process::exit(cascade_cli::agents::start(&workspace, &agent, model, port, args).await?)
        }
        Some(Command::Graph { command }) => codegraph::handle(&workspace, command),
        Some(Command::Rustclad { args }) => rustclad_cli::run(&args).map_err(anyhow::Error::msg),
        Some(Command::Brain { command }) => cascade_cli::brain::handle(&workspace, command),
        Some(Command::Profile { command }) => cascade_cli::profile::handle(command),
        Some(Command::Photos3d(args)) => cascade_cli::photogrammetry::handle(args),
        Some(Command::Train { command }) => train::agent::handle_train(command).await,
        Some(Command::Agent { command }) => train::agent::handle_agent(&workspace, command).await,
        Some(Command::Run {
            path,
            prompt,
            tokens,
            context,
            temperature,
            top_k,
            top_p,
            repeat_penalty,
            seed,
            system,
            raw,
            stats,
            mmproj,
            images,
            videos,
            frames,
            draft,
            helper,
        }) => {
            let options = engine::local::GenerateOptions {
                max_tokens: tokens,
                context,
                sampling: engine::sampler::SamplingParams {
                    temperature,
                    top_k,
                    top_p,
                    repeat_penalty,
                    repeat_window: 64,
                    seed,
                    ..Default::default()
                },
                system,
                apply_template: !raw,
                draft,
                helper,
                mtp: true,
            };
            let media: Vec<PathBuf> = images.into_iter().chain(videos).collect();
            if let Some(projector) = mmproj {
                let (report, media_report) = vision::run_local(&path, &projector, &prompt, &media, frames, &options)?;
                if stats {
                    eprintln!("{}", serde_json::json!({ "generation": report, "media": media_report }));
                }
                return Ok(());
            }
            anyhow::ensure!(media.is_empty(), "--image and --video need --mmproj <vision projector gguf>");
            let report = engine::run_local(&path, &prompt, &options)?;
            if stats {
                eprintln!("{}", serde_json::to_string(&report)?);
            }
            Ok(())
        }
    }
}
