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
use crate::tools::aur_custom_repo::repo::Repo;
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
    let mut satisfied = true;
    let repo = match args.command {
        Command::Docs => {
            print!("{}", state::docs()?);
            return Ok(ExitCode::SUCCESS);
        }
        Command::Add { repository, add } => {
            let mut repo = Repo::open(repository.into())?;
            maintain::add(&mut repo, &add)?;
            repo
        }
        Command::List { repository, list } => {
            let repo = Repo::open(repository.into())?;
            query::list(&repo, &list)?;
            repo
        }
        Command::Prune {
            repository,
            dry_run,
        } => {
            let repo = Repo::open(repository.into())?;
            maintain::prune(&repo, dry_run)?;
            repo
        }
        Command::ShowDeps {
            repository,
            packages,
        } => {
            let repo = Repo::open(repository.into())?;
            query::show_deps(&repo, &packages)?;
            repo
        }
        Command::CheckDeps { repository } => {
            let repo = Repo::open(repository.into())?;
            satisfied = query::check_deps(&repo)?;
            repo
        }
        Command::Remove {
            repository,
            packages,
        } => {
            let mut repo = Repo::open(repository.into())?;
            maintain::remove(&mut repo, &packages)?;
            repo
        }
        Command::Sign { repository, all } => {
            let repo = Repo::open(repository.into())?;
            maintain::sign(&repo, all)?;
            repo
        }
        Command::Sync { repository } => {
            let repo = Repo::open(repository.into())?;
            repo.publish()?;
            repo
        }
        Command::Check {
            repository,
            packages,
        } => {
            let repo = Repo::open(repository.into())?;
            update::check(&repo, &packages)?;
            repo
        }
        Command::Update {
            repository,
            packages,
            makepkg,
        } => {
            let mut repo = Repo::open(repository.into())?;
            update::update(&mut repo, &packages, makepkg)?;
            repo
        }
        Command::Rebuild {
            repository,
            packages,
            all,
            depends_on,
            makepkg,
        } => {
            let repo = Repo::open(repository.into())?;
            let targets = if all {
                RebuildTargets::All
            } else if depends_on.is_empty() {
                RebuildTargets::Packages(packages)
            } else {
                RebuildTargets::DependentsOf(depends_on)
            };
            update::rebuild(&repo, &targets, makepkg)?;
            repo
        }
        Command::Ignore { action } => ignore(action)?,
    };
    Ok(if satisfied && !repo.failed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn ignore(action: IgnoreCommand) -> Result<Repo> {
    let mut out = io::stdout().lock();
    let repo = match action {
        IgnoreCommand::Add {
            repository,
            package,
            version,
            reason,
        } => {
            let mut repo = Repo::open(repository.into())?;
            writeln!(out, "{package}: ignoring {version} ({reason})")?;
            repo.state.add_ignored(Ignore {
                package,
                version,
                reason,
            })?;
            repo
        }
        IgnoreCommand::Remove {
            repository,
            package,
            version,
        } => {
            let mut repo = Repo::open(repository.into())?;
            let removed = repo.state.remove_ignored(&package, version.as_deref())?;
            if removed == 0 {
                match version {
                    Some(version) => bail!("no ignored version {version} of {package}"),
                    None => bail!("no ignored versions of {package}"),
                }
            }
            writeln!(out, "{package}: removed {removed} ignored version(s)")?;
            repo
        }
        IgnoreCommand::List {
            repository,
            package,
        } => {
            let repo = Repo::open(repository.into())?;
            for entry in repo.state.ignores() {
                if package
                    .as_ref()
                    .is_some_and(|package| *package != entry.package)
                {
                    continue;
                }
                writeln!(out, "{} {}: {}", entry.package, entry.version, entry.reason)?;
            }
            repo
        }
    };
    Ok(repo)
}
