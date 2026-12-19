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
use crate::tools::aur_custom_repo::cli::{Command, IgnoreCommand, RepoArgs};
use crate::tools::aur_custom_repo::repo::Repo;
use crate::tools::aur_custom_repo::state::Ignore;
use crate::tools::aur_custom_repo::update::RebuildTargets;

impl Tool for AurCustomRepo {
    const ABOUT: &'static str =
        "Maintain a custom pacman repository of AUR packages built with aurutils";

    fn run(self) -> ExitCode {
        self.try_run().unwrap_or_else(|error| error.exit())
    }

    fn try_run(self) -> Result<ExitCode, clap::Error> {
        match run(self) {
            Ok(code) => Ok(code),
            Err(error) => match error.downcast::<clap::Error>() {
                Ok(usage) => Err(usage),
                Err(error) => {
                    eprintln!("Error: {error:?}");
                    Ok(ExitCode::FAILURE)
                }
            },
        }
    }
}

fn run(args: AurCustomRepo) -> Result<ExitCode> {
    log::set_verbose(args.verbose);
    let mut satisfied = true;
    let repository = args.repository;
    let repo = match args.command {
        Command::Docs => {
            print!("{}", state::docs()?);
            return Ok(ExitCode::SUCCESS);
        }
        Command::Add { add } => {
            let mut repo = Repo::open(repository.try_into()?)?;
            maintain::add(&mut repo, &add)?;
            repo
        }
        Command::List { list } => {
            let repo = Repo::open(repository.try_into()?)?;
            query::list(&repo, &list)?;
            repo
        }
        Command::Prune { dry_run } => {
            let repo = Repo::open(repository.try_into()?)?;
            maintain::prune(&repo, dry_run)?;
            repo
        }
        Command::ShowDeps { packages } => {
            let repo = Repo::open(repository.try_into()?)?;
            query::show_deps(&repo, &packages)?;
            repo
        }
        Command::CheckDeps => {
            let repo = Repo::open(repository.try_into()?)?;
            satisfied = query::check_deps(&repo)?;
            repo
        }
        Command::Remove { packages } => {
            let mut repo = Repo::open(repository.try_into()?)?;
            maintain::remove(&mut repo, &packages)?;
            repo
        }
        Command::Sign { all } => {
            let repo = Repo::open(repository.try_into()?)?;
            maintain::sign(&repo, all)?;
            repo
        }
        Command::Sync => {
            let repo = Repo::open(repository.try_into()?)?;
            repo.publish()?;
            repo
        }
        Command::Check { packages } => {
            let repo = Repo::open(repository.try_into()?)?;
            update::check(&repo, &packages)?;
            repo
        }
        Command::Update { packages, makepkg } => {
            let mut repo = Repo::open(repository.try_into()?)?;
            update::update(&mut repo, &packages, makepkg)?;
            repo
        }
        Command::Rebuild {
            packages,
            all,
            depends_on,
            makepkg,
        } => {
            let repo = Repo::open(repository.try_into()?)?;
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
        Command::Ignore { action } => ignore(repository, action)?,
    };
    Ok(if satisfied && !repo.failed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn ignore(repository: RepoArgs, action: IgnoreCommand) -> Result<Repo> {
    let mut out = io::stdout().lock();
    let repo = match action {
        IgnoreCommand::Add {
            package,
            version,
            reason,
        } => {
            let mut repo = Repo::open(repository.try_into()?)?;
            writeln!(out, "{package}: ignoring {version} ({reason})")?;
            repo.state.add_ignored(Ignore {
                package,
                version,
                reason,
            })?;
            repo
        }
        IgnoreCommand::Remove { package, version } => {
            let mut repo = Repo::open(repository.try_into()?)?;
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
        IgnoreCommand::List { package } => {
            let repo = Repo::open(repository.try_into()?)?;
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
