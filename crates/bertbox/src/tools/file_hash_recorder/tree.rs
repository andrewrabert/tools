//! The recorded files arranged as the directory tree their names spell.

use std::collections::BTreeMap;

use crate::tools::file_hash_recorder::record::FileRecord;
use crate::tools::file_hash_recorder::report::Records;

/// A directory of recorded files. The root directory holds every record it was made of.
#[derive(Default)]
pub struct Directory {
    /// The total size of the files recorded in and under this directory.
    pub size: u64,
    /// How many files are recorded in and under this directory.
    pub recorded: usize,
    pub directories: BTreeMap<String, Self>,
    pub files: BTreeMap<String, FileRecord>,
}

impl Directory {
    /// The tree of `records`, each placed by the `/`-separated name it is recorded under.
    pub fn of(records: Records) -> Self {
        let mut root = Self::default();
        for (name, record) in records {
            let size = record.fingerprint.stamp.size;
            let mut parents = name.split('/');
            let file = parents.next_back().unwrap_or_default();
            let mut directory = &mut root;
            directory.size += size;
            directory.recorded += 1;
            for parent in parents {
                directory = directory.directories.entry(parent.to_owned()).or_default();
                directory.size += size;
                directory.recorded += 1;
            }
            directory.files.insert(file.to_owned(), record);
        }
        root
    }

    /// The directory at `path`, a record name's leading directories with a `/` after each.
    pub fn directory(&self, path: &str) -> Option<&Self> {
        path.strip_suffix('/')?
            .split('/')
            .try_fold(self, |directory, name| directory.directories.get(name))
    }

    /// The file recorded as `name`.
    pub fn file(&self, name: &str) -> Option<&FileRecord> {
        match name.rsplit_once('/') {
            Some((parents, file)) => self.directory(&format!("{parents}/"))?.files.get(file),
            None => self.files.get(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::Directory;
    use crate::tools::file_hash_recorder::hash::Hashes;
    use crate::tools::file_hash_recorder::record::{FileRecord, Fingerprint, Stamp};
    use crate::tools::file_hash_recorder::report::Records;

    fn records(sized: &[(&str, u64)]) -> Records {
        sized
            .iter()
            .map(|&(name, size)| {
                let digest = size.to_string();
                let record = FileRecord {
                    fingerprint: Fingerprint {
                        stamp: Stamp { mtime: 0.0, size },
                        hashes: Hashes {
                            crc32: digest.clone(),
                            md5: digest.clone(),
                            sha1: digest.clone(),
                            sha256: digest,
                        },
                    },
                    archive_contents: BTreeMap::new(),
                };
                (name.to_owned(), record)
            })
            .collect()
    }

    #[test]
    fn a_directory_totals_the_files_recorded_under_it() {
        let root = Directory::of(records(&[("a/b/one", 1), ("a/two", 2), ("three", 4)]));
        assert_eq!((root.size, root.recorded), (7, 3));
        let a = &root.directories["a"];
        assert_eq!((a.size, a.recorded), (3, 2));
        let b = &a.directories["b"];
        assert_eq!((b.size, b.recorded), (1, 1));
        assert_eq!(a.files.keys().collect::<Vec<_>>(), ["two"]);
    }

    #[test]
    fn a_file_and_a_directory_are_found_by_the_name_they_are_recorded_under() {
        let root = Directory::of(records(&[("a/b/one", 1), ("a/two", 2), ("three", 4)]));
        let size = |name| root.file(name).map(|record| record.fingerprint.stamp.size);
        assert_eq!(size("a/b/one"), Some(1));
        assert_eq!(size("three"), Some(4));
        assert_eq!(size("a/b"), None);
        assert_eq!(size("a/b/two"), None);
        assert_eq!(root.directory("a/b/").map(|found| found.size), Some(1));
        assert!(root.directory("a/c/").is_none());
    }
}
