//! `MeetCC` daemon and CLI.

mod cli;
mod daemon;
mod modes;
mod paths;
mod pipeline;
mod server;
mod smoke;
mod view;

use anyhow::Context;
use clap::Parser;

use crate::cli::{Cli, Command};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    match cli.command {
        Command::Init => cli::init().context("init"),
        Command::Daemon { mock_asr, port } => {
            let mode = if mock_asr {
                modes::AsrMode::Mock
            } else {
                modes::AsrMode::Configured
            };
            daemon::run(mode, port).await
        }
        Command::Live { mock_asr } => {
            let mode = if mock_asr {
                modes::AsrMode::Mock
            } else {
                modes::AsrMode::Configured
            };
            view::run_live(mode).await
        }
        Command::Detect => daemon::detect_once(),
        Command::Models { command } => cli::models(command).await,
        Command::Auth { command } => cli::auth(command).await,
        Command::Actions { command } => cli::actions(command).await,
        Command::Transcribe { file, mock_asr } => {
            let mode = if mock_asr {
                modes::AsrMode::Mock
            } else {
                modes::AsrMode::Configured
            };
            pipeline::transcribe_file(&file, mode)
        }
        Command::SmokeTest { dir } => smoke::run(dir).await,
        Command::Devices => {
            cli::devices();
            Ok(())
        }
    }
}
