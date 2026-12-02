//! A custom pacman repository of AUR packages, built with aurutils.
mod alpm;
mod cli;
mod log;
mod maintain;
mod query;
mod repo;
mod state;
mod update;

use std::io::{self, Write};
use std::process::ExitCode;

use anyhow::{Result, bail};

use crate::tools::Tool;
pub use crate::tools::aur_custom_repo::cli::AurCustomRepo;
use crate::tools::aur_custom_repo::cli::{Command, IgnoreCommand};
use crate::tools::aur_custom_repo::repo::{Repo, Settings};
use crate::tools::aur_custom_repo::state::Ignore;
use crate::tools::aur_custom_repo::update::RebuildTargets;

impl Tool for AurCustomRepo {
    fn run(self) -> ExitCode {
        match run(self) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

fn run(args: AurCustomRepo) -> Result<ExitCode> {
    log::set_verbose(args.verbose);
    let mut repo = Repo::open(Settings {
        name: args.name,
        directory: args.directory,
        config: args.config,
        remote: args.remote,
        sign_key: args.sign_key,
    })?;
    let mut satisfied = true;
    match args.command {
        Command::Add(add) => maintain::add(&mut repo, &add)?,
        Command::List(list) => query::list(&repo, &list)?,
        Command::Prune { dry_run } => maintain::prune(&repo, dry_run)?,
        Command::ShowDeps { packages } => query::show_deps(&repo, &packages)?,
        Command::CheckDeps => satisfied = query::check_deps(&repo)?,
        Command::Remove { packages } => maintain::remove(&mut repo, &packages)?,
        Command::Sign { all } => maintain::sign(&repo, all)?,
        Command::Sync => repo.publish()?,
        Command::Check { packages } => update::check(&repo, &packages)?,
        Command::Update { packages, makepkg } => update::update(&mut repo, &packages, makepkg)?,
        Command::Rebuild {
            packages,
            all,
            depends_on,
            makepkg,
        } => {
            let targets = if all {
                RebuildTargets::All
            } else if depends_on.is_empty() {
                RebuildTargets::Packages(packages)
            } else {
                RebuildTargets::DependentsOf(depends_on)
            };
            update::rebuild(&repo, &targets, makepkg)?;
        }
        Command::Ignore { action } => ignore(&mut repo, action)?,
    }
    Ok(if satisfied && !repo.failed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn ignore(repo: &mut Repo, action: IgnoreCommand) -> Result<()> {
    let mut out = io::stdout().lock();
    match action {
        IgnoreCommand::Add {
            package,
            version,
            reason,
        } => {
            writeln!(out, "{package}: ignoring {version} ({reason})")?;
            repo.state.add_ignored(Ignore {
                package,
                version,
                reason,
            })?;
        }
        IgnoreCommand::Remove { package, version } => {
            let removed = repo.state.remove_ignored(&package, version.as_deref())?;
            if removed == 0 {
                match version {
                    Some(version) => bail!("no ignored version {version} of {package}"),
                    None => bail!("no ignored versions of {package}"),
                }
            }
            writeln!(out, "{package}: removed {removed} ignored version(s)")?;
        }
        IgnoreCommand::List { package } => {
            for entry in repo.state.ignores() {
                if package
                    .as_ref()
                    .is_some_and(|package| *package != entry.package)
                {
                    continue;
                }
                writeln!(out, "{} {}: {}", entry.package, entry.version, entry.reason)?;
            }
        }
    }
    Ok(())
}
