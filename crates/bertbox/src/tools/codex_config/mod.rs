//! User-level Codex setup reconciliation.
mod apply;
mod cli;
mod export;
mod files;
mod plugins;
mod spec;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;

pub use cli::CodexConfig;
use cli::Command;

impl crate::tools::Tool for CodexConfig {
    const ABOUT: &'static str =
        "Manage Codex settings, instructions, skills, agents, hooks and plugins";

    fn run(self) -> Result<ExitCode> {
        match self.command {
            Command::Docs => print!("{}", include_str!("docs.txt")),
            Command::New { kind } => print!("{}", kind.text()),
            Command::Apply { dir, host, dry_run } => {
                let config = spec::Definition::load(&dir, &host.resolve()?)?;
                apply::run(&config, &home()?, dry_run)?;
            }
            Command::Validate { dir, host } => {
                spec::Definition::load(&dir, &host.resolve()?)?;
                println!("Valid Codex definition");
            }
            Command::Export {
                dir,
                force,
                dry_run,
            } => {
                export::run(&home()?, &dir, force, dry_run)?;
            }
            Command::Update { dry_run } => apply::update(&home()?, dry_run)?,
        }
        Ok(ExitCode::SUCCESS)
    }
}

fn home() -> Result<PathBuf> {
    match std::env::var_os("CODEX_HOME").filter(|value| !value.is_empty()) {
        Some(path) => Ok(std::path::absolute(PathBuf::from(path))?),
        None => Ok(crate::dirs::home()?.join(".codex")),
    }
}
