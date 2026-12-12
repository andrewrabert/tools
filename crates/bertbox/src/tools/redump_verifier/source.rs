//! Where dumps are found and their hashes read: the filesystem, or only `file_info.db` records.
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{self, Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::tools::file_hash_recorder;
use crate::tools::redump_verifier::recorded::{Db, Recorded, Records};
use crate::walk;

pub enum Source {
    /// The filesystem, with hashes recorded by file-hash-recorder wherever still current.
    Disk(Records),
    /// Only what `file_info.db` databases record; nothing they record is read from disk.
    DbOnly(RecordedTree),
}

/// The files `file_info.db` databases record under some roots, and the directories holding them.
pub struct RecordedTree {
    files: HashMap<PathBuf, Recorded>,
    /// The files directly in each directory under a root, by name.
    dirs: HashMap<PathBuf, BTreeMap<String, PathBuf>>,
}

impl Source {
    /// Whether a file can be read and hashed when it has no record.
    pub fn reads_disk(&self) -> bool {
        matches!(self, Source::Disk(_))
    }

    pub fn is_dir(&self, path: &Path) -> Result<bool> {
        match self {
            Source::Disk(_) => Ok(fs::metadata(path)
                .with_context(|| format!("stat {}", path.display()))?
                .is_dir()),
            Source::DbOnly(tree) if tree.files.contains_key(path) => Ok(false),
            Source::DbOnly(tree) if tree.dirs.contains_key(path) => Ok(true),
            Source::DbOnly(_) => bail!("{} is not recorded in a file_info.db", path.display()),
        }
    }

    /// The files directly in `dir`, by name.
    pub fn files_in(&self, dir: &Path) -> Result<BTreeMap<String, PathBuf>> {
        match self {
            Source::Disk(_) => regular_files(dir),
            Source::DbOnly(tree) => Ok(tree.dirs.get(dir).cloned().unwrap_or_default()),
        }
    }

    /// What is recorded of the file at `path`; from disk, only while the file is unchanged.
    pub fn record(&self, path: &Path) -> Result<Option<Recorded>> {
        match self {
            Source::Disk(records) => records.current(path),
            Source::DbOnly(tree) => Ok(tree.files.get(path).cloned()),
        }
    }

    /// Every path to verify, deepest first, so renaming one never moves another still to come.
    pub fn targets(&self, roots: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let mut targets = BTreeSet::new();
        for root in roots {
            let root =
                path::absolute(root).with_context(|| format!("resolving {}", root.display()))?;
            match self {
                Source::Disk(_) if root.is_dir() => {
                    for entry in walk::entries(&root) {
                        let entry = entry?;
                        if entry.file_type().is_dir() || entry.path().is_dir() {
                            targets.insert(entry.into_path());
                        }
                    }
                }
                Source::DbOnly(tree) if tree.dirs.contains_key(&root) => {
                    targets.extend(
                        tree.dirs
                            .keys()
                            .filter(|dir| dir.starts_with(&root))
                            .cloned(),
                    );
                }
                Source::Disk(_) | Source::DbOnly(_) => {
                    targets.insert(root);
                }
            }
        }
        let mut targets: Vec<PathBuf> = targets.into_iter().collect();
        targets.sort_by_key(|path| Reverse(path.components().count()));
        Ok(targets)
    }
}

impl RecordedTree {
    /// What `db` records under each root.
    pub fn load(roots: &[PathBuf], db: &Db) -> Result<Self> {
        let roots = roots
            .iter()
            .map(|root| {
                path::absolute(root).with_context(|| format!("resolving {}", root.display()))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut databases = BTreeSet::new();
        for root in &roots {
            let database = db
                .for_path(root)?
                .with_context(|| format!("no file_info.db records {}", root.display()))?;
            databases.insert(database);
        }

        let under_root = |path: &Path| roots.iter().any(|root| path.starts_with(root));
        let mut files = HashMap::new();
        for database in databases {
            for (path, record) in file_hash_recorder::all_records(&database)? {
                if under_root(&path) {
                    files.insert(path, Recorded::from(record));
                }
            }
        }

        let mut dirs: HashMap<PathBuf, BTreeMap<String, PathBuf>> = HashMap::new();
        for path in files.keys() {
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                continue;
            };
            if under_root(parent) {
                let name = name
                    .to_str()
                    .with_context(|| format!("{} has no UTF-8 file name", path.display()))?;
                dirs.entry(parent.to_path_buf())
                    .or_default()
                    .insert(name.to_owned(), path.clone());
            }
            for dir in parent.ancestors().skip(1).take_while(|dir| under_root(dir)) {
                dirs.entry(dir.to_path_buf()).or_default();
            }
        }
        Ok(RecordedTree { files, dirs })
    }
}

/// The regular files directly in `dir`, by name, symlinks to files included.
fn regular_files(dir: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))? {
        let path = entry
            .with_context(|| format!("listing {}", dir.display()))?
            .path();
        if path.is_file() {
            files.insert(utf8_name(&path)?.to_owned(), path);
        }
    }
    Ok(files)
}

pub fn utf8_name(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .with_context(|| format!("{} has no UTF-8 file name", path.display()))
}
