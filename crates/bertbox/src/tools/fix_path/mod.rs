use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args as ClapArgs, Subcommand};

use crate::tools::Tool;

mod case_collisions;
mod non_utf8;
mod windows_invalid;

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct FixPath {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Fix paths with characters that are invalid on Windows
    WindowsInvalid(Fix),
    /// Fix names that are not valid UTF-8
    NonUtf8(NonUtf8),
    /// Fix sibling names that collide on a case-insensitive filesystem
    CaseCollisions(Fix),
}

#[derive(ClapArgs)]
struct Fix {
    /// Rename what is found; otherwise only report it
    #[arg(long)]
    fix: bool,
    /// Files or directories to search recursively
    #[arg(value_name = "PATH", required = true)]
    paths: Vec<PathBuf>,
}

#[derive(ClapArgs)]
struct NonUtf8 {
    #[command(flatten)]
    fix: Fix,
    /// List every name each non-UTF-8 name decodes to, by encoding, instead of one rename
    #[arg(long, conflicts_with = "fix")]
    list_candidates: bool,
}

/// A planned rename of `from` to `to`.
struct Rename {
    from: PathBuf,
    to: PathBuf,
}

impl Tool for FixPath {
    const ABOUT: &'static str = "Fix paths that break on other systems";

    fn run(self) -> ExitCode {
        match run(self.command) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

fn run(command: Command) -> Result<ExitCode> {
    match command {
        Command::WindowsInvalid(args) => apply(&args, windows_invalid::plan),
        Command::NonUtf8(args) if args.list_candidates => {
            non_utf8::list_candidates(&args.fix.paths)
        }
        Command::NonUtf8(args) => apply(&args.fix, non_utf8::plan),
        Command::CaseCollisions(args) => apply(&args, case_collisions::plan),
    }
}

/// Prints every rename planned under each root, committing them with `--fix`.
///
/// Exits nonzero when anything is found and not fixed, so the result can drive scripts.
fn apply(args: &Fix, plan: fn(&Path) -> Result<Vec<Rename>>) -> Result<ExitCode> {
    let mut found = 0;
    for root in &args.paths {
        require_exists(root)?;
        // Plan every rename under a root before touching disk, so errors surface first.
        for Rename { from, to } in plan(root)? {
            found += 1;
            if args.fix {
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)
                        .with_context(|| format!("failed to create {}", parent.display()))?;
                }
                fs::rename(&from, &to)
                    .with_context(|| format!("failed to rename {}", from.display()))?;
            }
            println!("{}\n{}\n", from.display(), to.display());
        }
    }
    if found > 0 && !args.fix {
        eprintln!("{found} found; --fix renames them");
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

fn require_exists(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_err() {
        bail!("path does not exist: {}", path.display());
    }
    Ok(())
}

/// Whether `path` is taken on disk.
fn occupied(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}
