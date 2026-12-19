mod archive;
mod cli;
mod config;
mod db;
mod hash;
mod locate;
pub mod record;
mod report;
pub mod scan;
mod update;
mod verify;
pub mod walk;

use std::path::{self, Path, PathBuf};
use std::process::{ExitCode, Termination};

use anyhow::{Context, Result, bail};

use crate::tools::Tool;
pub use crate::tools::file_hash_recorder::cli::FileHashRecorder;
use crate::tools::file_hash_recorder::config::{Action, Config, Database, Naming};
use crate::tools::file_hash_recorder::db::{FileInfoDb, Scope};
use crate::tools::file_hash_recorder::record::FileRecord;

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
    let root = path::absolute(root).with_context(|| format!("resolving {}", root.display()))?;
    let db_path = match &config.database {
        Database::Given(path) => {
            path::absolute(path).with_context(|| format!("resolving {}", path.display()))?
        }
        Database::Discovered(missing) => locate::database_for(&root, *missing)?,
    };
    FileInfoDb::with(&db_path, |db| {
        let root = if root == db_path {
            db.dir().to_path_buf()
        } else {
            root
        };

        let scope = scope_of(&root, db.dir())?;
        let records = db.records(&scope)?;
        match &config.action {
            Action::Size => report::size(&records, &root, config.naming)?,
            Action::List => {
                let listing = report::renamed(records, &scope, db.dir(), config.naming)?;
                report::print_json(&listing, config.json)?;
            }
            Action::Dupes => {
                let dupes = report::dupes(records, &scope, db.dir(), config.naming)?;
                report::print_json(&dupes, config.json)?;
            }
            Action::Verify => verify::run(&records, &root, db.dir())?,
            Action::Update(options) => {
                if matches!((&scope, config.naming), (Scope::Outside, Naming::Relative)) {
                    bail!(
                        "{} is not under the database directory {}",
                        root.display(),
                        db.dir().display()
                    );
                }
                update::run(db, &root, &records, options, config.naming, config.feedback)?;
            }
        }
        Ok(())
    })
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
