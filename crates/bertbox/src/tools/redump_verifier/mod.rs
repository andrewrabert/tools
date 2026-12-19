mod database;
mod dump;
mod recorded;
mod source;

use std::ffi::OsString;
use std::fs;
use std::path::{self, Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args as ClapArgs, Subcommand};

use crate::tools::Tool;
use crate::tools::redump_verifier::database::{Database, Refresh};
use crate::tools::redump_verifier::dump::Dump;
use crate::tools::redump_verifier::recorded::{Db, Records};
use crate::tools::redump_verifier::source::{RecordedTree, Source};

const UNKNOWN_PREFIX: &str = "unknown ";

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct RedumpVerifier {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Download every redump datfile into the cache
    Update,
    /// Verify dumps against the cached datfiles, downloading any missing first
    Verify(Verify),
}

#[derive(ClapArgs)]
struct Verify {
    /// Use the hashes in a listing written by `file-hash-recorder --list --absolute-paths`
    /// instead of each file's `file_info.db`
    #[arg(long, value_name = "FILE")]
    hashes: Option<PathBuf>,
    /// Use only what `file_info.db` records: find dumps among its records and never read or
    /// hash the files themselves
    #[arg(long, conflicts_with = "hashes")]
    db_only: bool,
    /// The `file_info.db` to use, instead of the nearest one above each path
    #[arg(long, value_name = "FILE", conflicts_with = "hashes")]
    db: Option<PathBuf>,
    /// Print the SHA-1 of each dump's files
    #[arg(long)]
    verbose: bool,
    /// Dumps, or directories to search recursively for them
    #[arg(value_name = "PATH", required = true)]
    paths: Vec<PathBuf>,
    #[command(flatten)]
    pub naming: NamingOptions,
}

impl Tool for RedumpVerifier {
    const ABOUT: &'static str =
        "Verify disc dumps against redump.org and name them after their match";

    fn run(self) -> ExitCode {
        let result = match self.command {
            Command::Update => Database::load(Refresh::All).map(|_| ExitCode::SUCCESS),
            Command::Verify(args) => verify_all(&args),
        };
        match result {
            Ok(code) => code,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

/// What verifying one path found.
enum Outcome {
    /// The path holds no dump.
    NotADump,
    /// The dump matches and already has its redump name.
    Validated,
    /// The dump matches under another name.
    Misnamed { target: PathBuf },
    /// The dump matches and was renamed.
    Renamed { target: PathBuf },
    /// No verified dump matches.
    NoMatch { renamed: Option<PathBuf> },
}

fn verify_all(args: &Verify) -> Result<ExitCode> {
    let database = Database::load(Refresh::Missing)?;
    let db = match &args.db {
        Some(path) => {
            Db::At(path::absolute(path).with_context(|| format!("resolving {}", path.display()))?)
        }
        None => Db::Nearest,
    };
    let source = match (&args.hashes, args.db_only) {
        (_, true) => Source::DbOnly(RecordedTree::load(&args.paths, &db)?),
        (Some(listing), false) => Source::Disk(Records::listing(listing)?),
        (None, false) => Source::Disk(Records::Database(db)),
    };

    let mut clean = true;
    for path in source.targets(&args.paths)? {
        let outcome = verify(&path, &database, &source, args);
        let shown = path.display();
        match outcome {
            Ok(Outcome::NotADump) => {}
            Ok(Outcome::Validated) => println!("✅ validated [path {shown}]"),
            Ok(Outcome::Renamed { target }) => {
                println!("ℹ️ renamed to {} [path {shown}]", target.display());
            }
            Ok(Outcome::Misnamed { target }) => {
                clean = false;
                println!(
                    "ℹ️ matches, but the name differs from {} [path {shown}]",
                    target.display()
                );
            }
            Ok(Outcome::NoMatch { renamed: None }) => {
                clean = false;
                println!("⚠️ no match [path {shown}]");
            }
            Ok(Outcome::NoMatch {
                renamed: Some(target),
            }) => {
                clean = false;
                println!(
                    "⚠️ no match, renamed to {} [path {shown}]",
                    target.display()
                );
            }
            Err(error) => {
                clean = false;
                eprintln!("💣 error processing {shown}: {error:#}");
            }
        }
    }
    Ok(if clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn verify(path: &Path, database: &Database, source: &Source, args: &Verify) -> Result<Outcome> {
    let Some(dump) = Dump::at(path, source)? else {
        return Ok(Outcome::NotADump);
    };
    let files = dump.sha1(source)?;
    if args.verbose {
        for (name, sha1) in &files {
            eprintln!("{sha1}  {name} [path {}]", path.display());
        }
    }
    let sha1: Vec<String> = files.into_iter().map(|(_, sha1)| sha1).collect();

    let Some(found) = database.find(&sha1) else {
        return no_match(path, args.naming.rename);
    };
    let mut name = format!("{}{}", found.name, dump.suffix);
    if !args.naming.no_prefix {
        name = format!("redump_{} {name}", found.system);
    }
    if name.contains('/') {
        bail!("the redump name {name:?} is not a file name");
    }
    let target = path.with_file_name(&name);
    if target == path {
        return Ok(Outcome::Validated);
    }
    if !args.naming.rename {
        return Ok(Outcome::Misnamed { target });
    }
    if fs::symlink_metadata(&target).is_ok() {
        bail!("{} already exists", target.display());
    }
    // Drop any extraction before the archive it came from moves.
    drop(dump);
    fs::rename(path, &target).with_context(|| format!("renaming to {}", target.display()))?;
    Ok(Outcome::Renamed { target })
}

/// Marks an unmatched dump by renaming it to "unknown <name>", when renaming.
fn no_match(path: &Path, rename: bool) -> Result<Outcome> {
    let name = path
        .file_name()
        .with_context(|| format!("{} has no file name", path.display()))?;
    if !rename || name.to_string_lossy().starts_with(UNKNOWN_PREFIX) {
        return Ok(Outcome::NoMatch { renamed: None });
    }
    let mut unknown = OsString::from(UNKNOWN_PREFIX);
    unknown.push(name);
    let mut target = path.with_file_name(&unknown);
    while fs::symlink_metadata(&target).is_ok() {
        unknown.push("_");
        target = path.with_file_name(&unknown);
    }
    fs::rename(path, &target).with_context(|| format!("renaming to {}", target.display()))?;
    Ok(Outcome::NoMatch {
        renamed: Some(target),
    })
}

#[derive(clap::Args, Debug)]
pub struct NamingOptions {
    /// Rename each dump to its redump name, and each unmatched one to "unknown <name>"
    #[arg(long)]
    rename: bool,
    /// Leave the "redump_<system> " prefix out of names
    #[arg(long)]
    no_prefix: bool,
}
