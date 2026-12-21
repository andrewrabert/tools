use std::fmt;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use crate::tools::file_hash_recorder::hash::Hashes;
use crate::tools::file_hash_recorder::report::Records;

/// A way a file on disk differs from its record.
pub enum Mismatch {
    Missing(PathBuf),
    Size(PathBuf),
    Unreadable(PathBuf, io::Error),
    Hash {
        algorithm: &'static str,
        path: PathBuf,
    },
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => write!(f, "File not found: {}", path.display()),
            Self::Size(path) => write!(f, "size mismatch: {}", path.display()),
            Self::Unreadable(path, error) => write!(f, "hashing {}: {error}", path.display()),
            Self::Hash { algorithm, path } => {
                write!(f, "{algorithm} mismatch: {}", path.display())
            }
        }
    }
}

/// Hashes each recorded file under `db_dir` and gives `verified` the file and its mismatches
/// with its record, none when it matches.
pub fn run(records: &Records, db_dir: &Path, mut verified: impl FnMut(&Path, Vec<Mismatch>)) {
    for (name, record) in records {
        let path = db_dir.join(name);
        let mut mismatches = Vec::new();
        match fs::metadata(&path) {
            Err(_) => mismatches.push(Mismatch::Missing(path.clone())),
            Ok(metadata) => {
                if metadata.len() != record.fingerprint.stamp.size {
                    mismatches.push(Mismatch::Size(path.clone()));
                }
                match File::open(&path).and_then(Hashes::of_reader) {
                    Err(hashing) => mismatches.push(Mismatch::Unreadable(path.clone(), hashing)),
                    Ok(computed) => {
                        let recorded = record.fingerprint.hashes.named();
                        for ((algorithm, actual), (_, expected)) in
                            computed.named().into_iter().zip(recorded)
                        {
                            if actual != expected {
                                mismatches.push(Mismatch::Hash {
                                    algorithm,
                                    path: path.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }
        verified(&path, mismatches);
    }
}
