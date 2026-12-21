mod archive;
mod browse;
mod cli;
mod config;
mod db;
mod hash;
mod locate;
pub mod record;
mod report;
pub mod scan;
mod tree;
mod tui;
mod update;
mod verify;
pub mod walk;

use std::path::{self, Path, PathBuf};
use std::process::{ExitCode, Termination};

use anyhow::{Context, Result, bail};
use indicatif::ProgressBar;

use crate::tools::Tool;
pub use crate::tools::file_hash_recorder::cli::FileHashRecorder;
use crate::tools::file_hash_recorder::config::{Action, Config, Database, Feedback};
use crate::tools::file_hash_recorder::db::{FileInfoDb, Scope};
use crate::tools::file_hash_recorder::record::FileRecord;
use crate::tools::file_hash_recorder::report::Records;
use crate::tools::file_hash_recorder::update::Event;

impl Tool for FileHashRecorder {
    const ABOUT: &'static str = "Record file hashes in a file_info.db and query them";

    fn run(self) -> ExitCode {
        Config::try_from(self)
            .and_then(|config| {
                config
                    .roots
                    .iter()
                    .try_for_each(|root| recorded(root, &config))
            })
            .report()
    }
}

fn recorded(root: &Path, config: &Config) -> Result<()> {
    let recording = Recording::locate(root, &config.database)?;
    match &config.action {
        Action::Size => {
            recording.with(|_, _, records| report::size(&records, &recording.root, config.naming))
        }
        Action::List => recording.with(|db, scope, records| {
            let listing = report::renamed(records, scope, db.dir(), config.naming)?;
            report::print_json(&listing, config.json)
        }),
        Action::Dupes => recording.with(|db, scope, records| {
            let listing = report::renamed(records, scope, db.dir(), config.naming)?;
            report::print_json(&report::dupes(&listing), config.json)
        }),
        Action::Verify => recording.with(|db, _, records| {
            println!("Verifying {}", recording.root.display());
            let progress = ProgressBar::new(records.len() as u64);
            let mut failed = false;
            verify::run(&records, db.dir(), |_, mismatches| {
                for mismatch in mismatches {
                    failed = true;
                    progress.suspend(|| {
                        tracing::error!(
                            target: "bertbox::tools::file_hash_recorder::verify",
                            "{mismatch}"
                        );
                    });
                }
                progress.inc(1);
            });
            progress.finish_and_clear();
            if failed {
                bail!("verification failed");
            }
            Ok(())
        }),
        Action::Update(options) => recording.with(|db, scope, records| {
            let plan = update::plan(db, &recording.root, scope, &records, options, config.naming)?;
            let progress = match config.feedback {
                Feedback::ProgressBar => {
                    println!("Processing {}", recording.root.display());
                    ProgressBar::new(plan.files() as u64)
                }
                Feedback::EachFile | Feedback::Silent => ProgressBar::hidden(),
            };
            plan.apply(db, options, |event| match (event, config.feedback) {
                (Event::Hashing(path), Feedback::EachFile) => {
                    println!("Processing {}", path.display());
                }
                (Event::Hashing(_), Feedback::ProgressBar | Feedback::Silent) => {}
                (Event::Hashed, _) => progress.inc(1),
                (Event::Skipped(error), _) => progress.suspend(|| {
                    tracing::error!(
                        target: "bertbox::tools::file_hash_recorder::update",
                        "{error:#}"
                    );
                }),
            })?;
            progress.finish_and_clear();
            Ok(())
        }),
        Action::Tui(options) => tui::run(recording, *options),
    }
}

/// A root and the `file_info.db` that records it.
struct Recording {
    root: PathBuf,
    db_path: PathBuf,
}

impl Recording {
    /// Finds the database of `root`. A root that is the database itself stands for the
    /// directory the database is in.
    fn locate(root: &Path, database: &Database) -> Result<Self> {
        let root = path::absolute(root).with_context(|| format!("resolving {}", root.display()))?;
        let db_path = match database {
            Database::Given(path) => {
                path::absolute(path).with_context(|| format!("resolving {}", path.display()))?
            }
            Database::Discovered(missing) => locate::database_for(&root, *missing)?,
        };
        let root = if root == db_path {
            db_path.parent().unwrap_or(&db_path).to_path_buf()
        } else {
            root
        };
        Ok(Self { root, db_path })
    }

    fn db_dir(&self) -> &Path {
        self.db_path.parent().unwrap_or(&self.db_path)
    }

    /// The records of the database that the root covers.
    fn scope(&self) -> Result<Scope> {
        scope_of(&self.root, self.db_dir())
    }

    /// Runs `body` on the database, opened to be changed and created if it is missing, with
    /// the scope of the root and the records in it.
    fn with<R>(
        &self,
        body: impl FnOnce(&mut FileInfoDb, &Scope, Records) -> Result<R>,
    ) -> Result<R> {
        FileInfoDb::with(&self.db_path, |db| {
            let scope = self.scope()?;
            let records = db.records(&scope)?;
            body(db, &scope, records)
        })
    }

    /// The records in the scope of the root, read without creating or changing the database.
    fn records(&self) -> Result<Records> {
        FileInfoDb::read(&self.db_path, |db| db.records(&self.scope()?))
    }
}

/// The record of the file at `path` in the `file_info.db` at `db_path`, if it records it.
pub fn record_in(db_path: &Path, path: &Path) -> Result<Option<FileRecord>> {
    let path = path::absolute(path).with_context(|| format!("resolving {}", path.display()))?;
    FileInfoDb::read(db_path, |db| {
        let Scope::File(name) = scope_of(&path, db.dir())? else {
            return Ok(None);
        };
        Ok(db.records(&Scope::File(name.clone()))?.remove(&name))
    })
}

/// The database in `path`'s directory or the nearest above it, never reading `path` itself.
pub fn database_above(path: &Path) -> Result<Option<PathBuf>> {
    locate::enclosing(path)
}

/// Every record in the `file_info.db` at `db_path`, by absolute path.
pub fn all_records(db_path: &Path) -> Result<Vec<(PathBuf, FileRecord)>> {
    FileInfoDb::read(db_path, |db| {
        let dir = db.dir().to_path_buf();
        Ok(db
            .records(&Scope::All)?
            .into_iter()
            .map(|(name, record)| (dir.join(name), record))
            .collect())
    })
}

fn scope_of(root: &Path, db_dir: &Path) -> Result<Scope> {
    if root == db_dir {
        return Ok(Scope::All);
    }
    if !root.starts_with(db_dir) {
        return Ok(Scope::Outside);
    }
    let relative = scan::relative_name(root, db_dir)?;
    Ok(if root.is_dir() {
        Scope::Under(format!("{relative}/"))
    } else {
        Scope::File(relative)
    })
}
