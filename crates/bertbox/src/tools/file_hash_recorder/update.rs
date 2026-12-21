use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, Result, bail};

use crate::pool;
use crate::tools::file_hash_recorder::archive::{self, FileKind};
use crate::tools::file_hash_recorder::config::{
    ArchivePolicy, Naming, OnError, Rehash, UpdateOptions,
};
use crate::tools::file_hash_recorder::db::{FileInfoDb, Scope};
use crate::tools::file_hash_recorder::record::{ArchiveContents, ContentKey, FileRecord, Stamp};
use crate::tools::file_hash_recorder::report::Records;
use crate::tools::file_hash_recorder::scan;
use crate::tools::file_hash_recorder::walk;

struct Pending {
    path: PathBuf,
    name: String,
    stamp: Stamp,
    kind: FileKind,
}

type ArchiveCache = Mutex<HashMap<ContentKey, ArchiveContents>>;

/// What an update of a root does to its database: the files to hash and the records to forget.
pub struct Plan {
    pending: Vec<Pending>,
    unchanged: usize,
    gone: Vec<String>,
    cache: ArchiveCache,
}

/// A step of applying a plan.
pub enum Event<'a> {
    /// A file starts being hashed. Files are hashed in parallel, so this comes from any thread.
    Hashing(&'a Path),
    /// A file is done being hashed, whether it worked or not.
    Hashed,
    /// A file could not be hashed and is left out.
    Skipped(&'a anyhow::Error),
}

/// What applying a plan did to the database.
#[derive(Clone, Copy, Debug)]
pub struct Summary {
    pub recorded: usize,
    pub skipped: usize,
    pub unchanged: usize,
    /// Records forgotten because their file is gone.
    pub removed: usize,
}

/// Walks `root` to plan the update of its `recorded` files.
pub fn plan(
    db: &FileInfoDb,
    root: &Path,
    scope: &Scope,
    recorded: &Records,
    options: &UpdateOptions,
    naming: Naming,
) -> Result<Plan> {
    if matches!((scope, naming), (Scope::Outside, Naming::Relative)) {
        bail!(
            "{} is not under the database directory {}",
            root.display(),
            db.dir().display()
        );
    }
    let mut found = BTreeSet::new();
    let mut pending = Vec::new();
    for path in walk::files_under(root)? {
        if path == db.path {
            continue;
        }
        let name = match naming {
            Naming::Absolute => scan::utf8_name(&path)?,
            Naming::Relative => scan::relative_name(&path, db.dir())?,
        };
        let metadata = fs::metadata(&path).with_context(|| format!("stat {}", path.display()))?;
        let stamp = Stamp::try_from(&metadata)?;
        let kind = FileKind::of(&path);
        found.insert(name.clone());
        match (recorded.get(&name), options.rehash, options.archives, kind) {
            (Some(record), Rehash::Changed, ArchivePolicy::Record(_), FileKind::Archive)
                if record.fingerprint.stamp == stamp && !record.archive_contents.is_empty() => {}
            (Some(record), Rehash::Changed, ArchivePolicy::Ignore, _)
            | (Some(record), Rehash::Changed, _, FileKind::Plain)
                if record.fingerprint.stamp == stamp => {}
            _ => pending.push(Pending {
                path,
                name,
                stamp,
                kind,
            }),
        }
    }

    Ok(Plan {
        unchanged: found.len() - pending.len(),
        pending,
        gone: recorded
            .keys()
            .filter(|name| !found.contains(*name))
            .cloned()
            .collect(),
        cache: Mutex::new(
            recorded
                .values()
                .map(|record| {
                    (
                        record.fingerprint.content_key(),
                        record.archive_contents.clone(),
                    )
                })
                .collect(),
        ),
    })
}

impl Plan {
    /// The number of files to hash.
    pub const fn files(&self) -> usize {
        self.pending.len()
    }

    /// Hashes the planned files into `db` and forgets the records of the files that are gone,
    /// telling `observe` each step.
    pub fn apply(
        self,
        db: &mut FileInfoDb,
        options: &UpdateOptions,
        observe: impl Fn(Event<'_>) + Sync,
    ) -> Result<Summary> {
        let mut summary = Summary {
            recorded: 0,
            skipped: 0,
            unchanged: self.unchanged,
            removed: self.gone.len(),
        };
        let cache = self.cache;
        pool::run(
            self.pending,
            options.jobs,
            |pending| {
                observe(Event::Hashing(&pending.path));
                process(pending, options.archives, &cache)
            },
            |pending, record| {
                observe(Event::Hashed);
                match (record, options.on_error) {
                    (Ok(record), _) => {
                        db.upsert(&pending.name, &record)?;
                        summary.recorded += 1;
                    }
                    (Err(error), on_error) => {
                        let error = error
                            .context(format!("error processing \"{}\"", pending.path.display()));
                        match on_error {
                            OnError::Abort => return Err(error),
                            OnError::Skip => {
                                observe(Event::Skipped(&error));
                                summary.skipped += 1;
                            }
                        }
                    }
                }
                Ok(())
            },
        )?;

        for name in &self.gone {
            db.delete(name)?;
        }
        Ok(summary)
    }
}

fn process(pending: &Pending, archives: ArchivePolicy, cache: &ArchiveCache) -> Result<FileRecord> {
    let fingerprint = scan::fingerprint_as_of(&pending.path, pending.stamp)?;
    let archive_contents = match archives {
        ArchivePolicy::Ignore => ArchiveContents::new(),
        ArchivePolicy::Record(extraction) => {
            let key = fingerprint.content_key();
            let known = cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&key)
                .cloned()
                .unwrap_or_default();
            let contents = match pending.kind {
                FileKind::Archive if known.is_empty() => {
                    archive::contents(&pending.path, extraction)?
                }
                FileKind::Archive | FileKind::Plain => known,
            };
            cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key, contents.clone());
            contents
        }
    };
    Ok(FileRecord {
        fingerprint,
        archive_contents,
    })
}
