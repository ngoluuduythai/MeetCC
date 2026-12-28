//! Command-line interface.

use std::path::PathBuf;

use anyhow::Context;
use clap::{Parser, Subcommand};
use meetcc_actions::{run_action, ActionContext, ActionsFile, DEFAULT_ACTIONS_TOML};
use meetcc_asr::{ModelCache, ModelId};
use meetcc_audio::CpalSource;
use meetcc_core::AppConfig;
use meetcc_llm::{provider_from_id, ChatGptOAuth, CredentialStore};

use crate::paths::AppPaths;

/// `MeetCC` — meeting detection, live captions, and post-meeting actions.
#[derive(Debug, Parser)]
#[command(name = "meetcc", version, about)]
pub(crate) struct Cli {
    /// Subcommand.
    #[command(subcommand)]
    pub(crate) command: Command,
}

/// Top-level commands.
#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Write default config and actions files.
    Init,
    /// Run the detector, recorder, caption pipeline, and local API server.
    Daemon {
        /// Use the deterministic mock transcriber.
        #[arg(long)]
        mock_asr: bool,
        /// Override the API port.
        #[arg(long)]
        port: Option<u16>,
    },
    /// Terminal live caption view (starts capture immediately).
    Live {
        /// Use the deterministic mock transcriber.
        #[arg(long)]
        mock_asr: bool,
    },
    /// Print one detector observation.
    Detect,
    /// Model cache commands.
    Models {
        /// Models subcommand.
        #[command(subcommand)]
        command: ModelsCommand,
    },
    /// Authentication commands.
    Auth {
        /// Auth subcommand.
        #[command(subcommand)]
        command: AuthCommand,
    },
    /// Post-caption actions.
    Actions {
        /// Actions subcommand.
        #[command(subcommand)]
        command: ActionsCommand,
    },
    /// Transcribe a WAV file.
    Transcribe {
        /// Path to a WAV file.
        file: PathBuf,
        /// Use the mock transcriber.
        #[arg(long)]
        mock_asr: bool,
    },
    /// End-to-end smoke test with synthetic audio, mock ASR, and mock LLM.
    SmokeTest {
        /// Output directory.
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// List capture devices.
    Devices,
}

/// `meetcc models` subcommands.
#[derive(Debug, Subcommand)]
pub(crate) enum ModelsCommand {
    /// Download `TinyASR` models from `HuggingFace`.
    Download {
        /// Model family stem (`en-ru-uk`, `vi`, ...).
        #[arg(long, default_value = "en-ru-uk")]
        model: String,
    },
}

/// `meetcc auth` subcommands.
#[derive(Debug, Subcommand)]
pub(crate) enum AuthCommand {
    /// Sign in with `ChatGPT` (PKCE loopback).
    Chatgpt,
    /// Show stored `ChatGPT` account status.
    Status,
}

/// `meetcc actions` subcommands.
#[derive(Debug, Subcommand)]
pub(crate) enum ActionsCommand {
    /// Run one configured action.
    Run {
        /// Action id.
        #[arg(long)]
        action: String,
        /// Transcript file.
        #[arg(long)]
        transcript_file: PathBuf,
        /// Force the mock LLM.
        #[arg(long)]
        mock_llm: bool,
    },
}

/// Write default config files.
///
/// # Errors
///
/// Returns an error when directories or files cannot be written.
pub(crate) fn init() -> anyhow::Result<()> {
    let paths = AppPaths::discover()?;
    paths.ensure_dirs()?;
    if paths.config_file.exists() {
        println!("config already exists: {}", paths.config_file.display());
    } else {
        let cfg = AppConfig::default();
        std::fs::write(&paths.config_file, cfg.to_toml()?)?;
        println!("wrote {}", paths.config_file.display());
    }
    if paths.actions_file.exists() {
        println!("actions already exists: {}", paths.actions_file.display());
    } else {
        std::fs::write(&paths.actions_file, DEFAULT_ACTIONS_TOML)?;
        println!("wrote {}", paths.actions_file.display());
    }
    println!("MeetCC is GPL-3.0-or-later. See LICENSE.");
    Ok(())
}

/// Model download.
///
/// # Errors
///
/// Returns an error when the download fails.
pub(crate) async fn models(command: ModelsCommand) -> anyhow::Result<()> {
    match command {
        ModelsCommand::Download { model } => {
            let paths = AppPaths::discover()?;
            paths.ensure_dirs()?;
            let cache = ModelCache::new(&paths.models_dir);
            cache
                .download(&ModelId::parse(&model))
                .await
                .context("download models")?;
            println!("models ready in {}", paths.models_dir.display());
            Ok(())
        }
    }
}

/// Auth commands.
///
/// # Errors
///
/// Returns an error when sign-in fails.
pub(crate) async fn auth(command: AuthCommand) -> anyhow::Result<()> {
    let paths = AppPaths::discover()?;
    paths.ensure_dirs()?;
    let store = CredentialStore::new(&paths.credentials_dir);
    match command {
        AuthCommand::Chatgpt => {
            let account = ChatGptOAuth::new(store).sign_in().await?;
            println!(
                "signed in as {} (client_id {})",
                account.email.unwrap_or(account.subject),
                account.client_id
            );
            Ok(())
        }
        AuthCommand::Status => {
            match store.load_account()? {
                Some(account) => {
                    println!(
                        "chatgpt: {} client_id={}",
                        account.email.unwrap_or(account.subject),
                        account.client_id
                    );
                }
                None => println!("chatgpt: not signed in"),
            }
            Ok(())
        }
    }
}

/// Run an action from the CLI.
///
/// # Errors
///
/// Returns an error when the action fails.
pub(crate) async fn actions(command: ActionsCommand) -> anyhow::Result<()> {
    match command {
        ActionsCommand::Run {
            action,
            transcript_file,
            mock_llm,
        } => {
            let paths = AppPaths::discover()?;
            paths.ensure_dirs()?;
            let transcript = std::fs::read_to_string(&transcript_file)
                .with_context(|| format!("read {}", transcript_file.display()))?;
            let actions_text = if paths.actions_file.exists() {
                std::fs::read_to_string(&paths.actions_file)?
            } else {
                DEFAULT_ACTIONS_TOML.to_string()
            };
            let file = ActionsFile::from_toml(&actions_text)?;
            let cfg = paths.load_config()?;
            let store = CredentialStore::new(&paths.credentials_dir);
            let llm_mode = if mock_llm {
                crate::modes::LlmMode::Mock
            } else {
                crate::modes::LlmMode::Configured
            };
            let provider_id = match llm_mode {
                crate::modes::LlmMode::Mock => "mock",
                crate::modes::LlmMode::Configured => cfg.llm.provider.as_str(),
            };
            let provider = provider_from_id(
                provider_id,
                &cfg.llm.model,
                cfg.llm.openai_compat_base_url.as_deref(),
                &store,
            )?;
            let ctx = ActionContext {
                transcript,
                app: "manual".into(),
                date: chrono::Local::now().date_naive().to_string(),
                duration: "unknown".into(),
                language: cfg.asr.language.unwrap_or_else(|| "en".into()),
                notes_dir: paths.notes_dir.clone(),
            };
            let result =
                run_action(&file, &action, &ctx, provider.as_ref(), &cfg.llm.model).await?;
            println!("{}", result.text);
            if let Some(path) = result.path {
                println!("wrote {}", path.display());
            }
            Ok(())
        }
    }
}

/// List input devices.
pub(crate) fn devices() {
    match CpalSource::open(None) {
        Ok(_) => println!("default input device opened successfully"),
        Err(err) => println!("default input device: {err}"),
    }
}
