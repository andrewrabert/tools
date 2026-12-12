//! Hashes recorded by file-hash-recorder, so files need not be read again.
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{self, Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::tools::file_hash_recorder;
use crate::tools::file_hash_recorder::record::{FileRecord, Stamp};

/// What file-hash-recorder recorded of a file.
#[derive(Clone, Deserialize)]
pub struct Recorded {
    #[serde(flatten)]
    stamp: RecordedStamp,
    pub sha1: String,
    /// The SHA-1 of each file inside an archive, by its path in the archive.
    #[serde(default)]
    pub archive_contents: BTreeMap<String, Content>,
}

#[derive(Clone, Deserialize)]
struct RecordedStamp {
    mtime: f64,
    size: u64,
}

#[derive(Clone, Deserialize)]
pub struct Content {
    pub sha1: String,
}

impl From<FileRecord> for Recorded {
    fn from(record: FileRecord) -> Self {
        Recorded {
            stamp: RecordedStamp {
                mtime: record.fingerprint.stamp.mtime,
                size: record.fingerprint.stamp.size,
            },
            sha1: record.fingerprint.hashes.sha1,
            archive_contents: record
                .archive_contents
                .into_iter()
                .map(|(name, entry)| {
                    let content = Content {
                        sha1: entry.hashes.sha1,
                    };
                    (name, content)
                })
                .collect(),
        }
    }
}

/// Which `file_info.db` records a file.
#[derive(Clone)]
pub enum Db {
    /// The one in the file's directory or the nearest above it.
    Nearest,
    /// The one at this path.
    At(PathBuf),
}

impl Db {
    /// The database recording `path`, if there is one.
    pub fn for_path(&self, path: &Path) -> Result<Option<PathBuf>> {
        match self {
            Db::Nearest => file_hash_recorder::database_above(path),
            Db::At(db) => Ok(Some(db.clone())),
        }
    }
}

/// Where recorded hashes come from.
pub enum Records {
    /// A `file_info.db`.
    Database(Db),
    /// A listing written by `file-hash-recorder --list --absolute-paths`.
    Listing(HashMap<PathBuf, Recorded>),
    /// Nowhere: every file is hashed.
    None,
}

impl Records {
    pub fn listing(path: &Path) -> Result<Self> {
        let text = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let listing = serde_json::from_slice(&text)
            .with_context(|| format!("decoding {}", path.display()))?;
        Ok(Records::Listing(listing))
    }

    /// The record of the file at `path`, unless it is missing or the file changed since.
    pub fn current(&self, path: &Path) -> Result<Option<Recorded>> {
        let path = path::absolute(path).with_context(|| format!("resolving {}", path.display()))?;
        let recorded = match self {
            Records::Database(db) => match db.for_path(&path)? {
                Some(db) => file_hash_recorder::record_in(&db, &path)?.map(Recorded::from),
                None => None,
            },
            Records::Listing(listing) => listing.get(&path).cloned(),
            Records::None => return Ok(None),
        };
        let metadata = fs::metadata(&path).with_context(|| format!("stat {}", path.display()))?;
        let stamp = Stamp::try_from(&metadata)?;
        Ok(recorded.filter(|recorded| {
            recorded.stamp.size == stamp.size
                && recorded.stamp.mtime.to_bits() == stamp.mtime.to_bits()
        }))
    }
}
