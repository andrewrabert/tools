//! The records of a scope as the terminal UI browses them: the recorded tree line by line,
//! and the duplicate groups.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use byte_unit::{Byte, UnitType};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::tools::file_hash_recorder::record::{FileRecord, Fingerprint};
use crate::tools::file_hash_recorder::report::{self, Records};
use crate::tools::file_hash_recorder::tree::Directory;

/// Something the recorded tree shows, named as the database names it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entry {
    /// A directory, by the leading directories of a record name with a `/` after each.
    Directory(String),
    /// A recorded file, by its record name.
    File(String),
    /// A file recorded in the contents of an archive.
    Member { archive: String, name: String },
}

impl Entry {
    /// The directories that enclose the file recorded as `name`, outermost first.
    pub fn enclosing(name: &str) -> impl Iterator<Item = Self> {
        name.match_indices('/')
            .map(|(slash, _)| Self::Directory(name[..=slash].to_owned()))
    }

    /// What this entry is listed under in the tree, or `None` at the top of the tree.
    pub fn parent(&self) -> Option<Self> {
        match self {
            Self::Directory(path) => {
                let (parents, _) = path.strip_suffix('/')?.rsplit_once('/')?;
                Some(Self::Directory(format!("{parents}/")))
            }
            Self::File(name) => {
                let (parents, _) = name.rsplit_once('/')?;
                Some(Self::Directory(format!("{parents}/")))
            }
            Self::Member { archive, .. } => Some(Self::File(archive.clone())),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    Open,
    Closed,
    /// Nothing is recorded inside it.
    Leaf,
}

/// One line of the recorded tree.
#[derive(Debug, PartialEq)]
pub struct Row {
    pub entry: Entry,
    pub depth: u16,
    pub name: String,
    pub size: u64,
    pub fold: Fold,
    /// The files recorded under a directory or in an archive.
    pub files: Option<usize>,
    pub mtime: Option<f64>,
}

/// Recorded files with the same size and hashes.
#[derive(Debug, PartialEq, Eq)]
pub struct DuplicateGroup {
    /// The size of each file.
    pub size: u64,
    /// The record names of the files.
    pub names: Vec<String>,
}

impl DuplicateGroup {
    /// The space freed by keeping only one of the files.
    pub const fn reclaimable(&self) -> u64 {
        self.size
            .saturating_mul((self.names.len() as u64).saturating_sub(1))
    }
}

/// One line of the duplicate groups: a group, then each of its files.
#[derive(Clone, Copy)]
pub enum DuplicateRow {
    Group(usize),
    File { group: usize, file: usize },
}

/// What is recorded for an entry of the tree.
pub enum Detail<'a> {
    Directory {
        path: &'a str,
        directory: &'a Directory,
    },
    File {
        name: &'a str,
        record: &'a FileRecord,
        duplicates: Option<&'a DuplicateGroup>,
    },
    Member {
        archive: &'a str,
        name: &'a str,
        fingerprint: &'a Fingerprint,
    },
}

/// The records of a scope as they are browsed.
pub struct Browsed {
    /// The scope in words.
    pub scope: String,
    pub tree: Directory,
    /// The duplicate groups, the one that frees the most space first.
    pub duplicates: Vec<DuplicateGroup>,
    pub duplicate_rows: Vec<DuplicateRow>,
    group_of: BTreeMap<String, usize>,
}

impl Browsed {
    pub fn of(scope: String, records: Records) -> Self {
        let mut duplicates: Vec<DuplicateGroup> = report::dupes(&records)
            .into_iter()
            .map(|names| DuplicateGroup {
                size: names
                    .first()
                    .and_then(|name| records.get(*name))
                    .map_or(0, |record| record.fingerprint.stamp.size),
                names: names.into_iter().cloned().collect(),
            })
            .collect();
        duplicates.sort_by_key(|group| Reverse(group.reclaimable()));
        let mut duplicate_rows = Vec::new();
        let mut group_of = BTreeMap::new();
        for (group, duplicate) in duplicates.iter().enumerate() {
            duplicate_rows.push(DuplicateRow::Group(group));
            for (file, name) in duplicate.names.iter().enumerate() {
                duplicate_rows.push(DuplicateRow::File { group, file });
                group_of.insert(name.clone(), group);
            }
        }
        Self {
            scope,
            tree: Directory::of(records),
            duplicates,
            duplicate_rows,
            group_of,
        }
    }

    /// The space freed by keeping one file of every duplicate group.
    pub fn reclaimable(&self) -> u64 {
        self.duplicates
            .iter()
            .map(DuplicateGroup::reclaimable)
            .sum()
    }

    /// The lines of the tree with the `open` directories and archives unfolded, or, when
    /// `filter` is not empty, the files whose record name contains it.
    pub fn rows(&self, open: &BTreeSet<Entry>, filter: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        if filter.is_empty() {
            unfold(&self.tree, "", 0, open, &mut rows);
        } else {
            matching(&self.tree, "", &filter.to_lowercase(), &mut rows);
        }
        rows
    }

    pub fn detail<'a>(&'a self, entry: &'a Entry) -> Option<Detail<'a>> {
        Some(match entry {
            Entry::Directory(path) => Detail::Directory {
                path,
                directory: self.tree.directory(path)?,
            },
            Entry::File(name) => Detail::File {
                name,
                record: self.tree.file(name)?,
                duplicates: self
                    .group_of
                    .get(name)
                    .and_then(|group| self.duplicates.get(*group)),
            },
            Entry::Member { archive, name } => Detail::Member {
                archive,
                name,
                fingerprint: self.tree.file(archive)?.archive_contents.get(name)?,
            },
        })
    }

    /// The file listed after the file recorded as `name` in its duplicate group, the first
    /// one after the last.
    pub fn duplicate_after(&self, name: &str) -> Option<&str> {
        let names = &self.duplicates.get(*self.group_of.get(name)?)?.names;
        let listed = names.iter().position(|other| other == name)?;
        names.get((listed + 1) % names.len()).map(String::as_str)
    }
}

fn unfold(
    directory: &Directory,
    path: &str,
    depth: u16,
    open: &BTreeSet<Entry>,
    rows: &mut Vec<Row>,
) {
    for (name, child) in &directory.directories {
        let path = format!("{path}{name}/");
        let entry = Entry::Directory(path.clone());
        let fold = if open.contains(&entry) {
            Fold::Open
        } else {
            Fold::Closed
        };
        rows.push(Row {
            entry,
            depth,
            name: format!("{name}/"),
            size: child.size,
            fold,
            files: Some(child.recorded),
            mtime: None,
        });
        if fold == Fold::Open {
            unfold(child, &path, depth.saturating_add(1), open, rows);
        }
    }
    for (name, record) in &directory.files {
        let archive = format!("{path}{name}");
        let entry = Entry::File(archive.clone());
        let fold = match (record.archive_contents.is_empty(), open.contains(&entry)) {
            (true, _) => Fold::Leaf,
            (false, true) => Fold::Open,
            (false, false) => Fold::Closed,
        };
        rows.push(Row {
            entry,
            depth,
            name: name.clone(),
            size: record.fingerprint.stamp.size,
            fold,
            files: match fold {
                Fold::Leaf => None,
                Fold::Open | Fold::Closed => Some(record.archive_contents.len()),
            },
            mtime: Some(record.fingerprint.stamp.mtime),
        });
        if fold == Fold::Open {
            for (member, fingerprint) in &record.archive_contents {
                rows.push(Row {
                    entry: Entry::Member {
                        archive: archive.clone(),
                        name: member.clone(),
                    },
                    depth: depth.saturating_add(1),
                    name: member.clone(),
                    size: fingerprint.stamp.size,
                    fold: Fold::Leaf,
                    files: None,
                    mtime: Some(fingerprint.stamp.mtime),
                });
            }
        }
    }
}

fn matching(directory: &Directory, path: &str, filter: &str, rows: &mut Vec<Row>) {
    for (name, child) in &directory.directories {
        matching(child, &format!("{path}{name}/"), filter, rows);
    }
    for (name, record) in &directory.files {
        let name = format!("{path}{name}");
        if name.to_lowercase().contains(filter) {
            rows.push(Row {
                entry: Entry::File(name.clone()),
                depth: 0,
                name,
                size: record.fingerprint.stamp.size,
                fold: Fold::Leaf,
                files: None,
                mtime: Some(record.fingerprint.stamp.mtime),
            });
        }
    }
}

/// A size as `--size` prints it for people.
pub fn bytes(size: u64) -> String {
    format!(
        "{:.1}",
        Byte::from_u64(size).get_appropriate_unit(UnitType::Binary)
    )
}

/// A recorded mtime in the local time zone, or the recorded number when it is not a time.
pub fn modified(mtime: f64) -> String {
    SignedDuration::try_from_secs_f64(mtime)
        .and_then(Timestamp::from_duration)
        .map_or_else(
            |_| mtime.to_string(),
            |timestamp| {
                timestamp
                    .to_zoned_datetime(TimeZone::system())
                    .strftime("%Y-%m-%d %H:%M:%S")
                    .to_string()
            },
        )
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{Browsed, Detail, Entry, Fold, bytes};
    use crate::tools::file_hash_recorder::hash::Hashes;
    use crate::tools::file_hash_recorder::record::{FileRecord, Fingerprint, Stamp};

    /// A fingerprint whose hashes are `content`, so equal content is a duplicate.
    fn fingerprint(size: u64, content: &str) -> Fingerprint {
        Fingerprint {
            stamp: Stamp { mtime: 0.0, size },
            hashes: Hashes {
                crc32: content.to_owned(),
                md5: content.to_owned(),
                sha1: content.to_owned(),
                sha256: content.to_owned(),
            },
        }
    }

    fn browsed() -> Browsed {
        let plain = |size, content| FileRecord {
            fingerprint: fingerprint(size, content),
            archive_contents: BTreeMap::new(),
        };
        let archive = FileRecord {
            fingerprint: fingerprint(5, "archive"),
            archive_contents: BTreeMap::from([(
                "inner/member".to_owned(),
                fingerprint(9, "member"),
            )]),
        };
        Browsed::of(
            String::new(),
            BTreeMap::from([
                ("dir/Plain.txt".to_owned(), plain(3, "same")),
                ("copy.txt".to_owned(), plain(3, "same")),
                ("big-a".to_owned(), plain(100, "big")),
                ("big-b".to_owned(), plain(100, "big")),
                ("pack.zip".to_owned(), archive),
            ]),
        )
    }

    fn names(browsed: &Browsed, open: &BTreeSet<Entry>, filter: &str) -> Vec<String> {
        browsed
            .rows(open, filter)
            .into_iter()
            .map(|row| format!("{}{}", "  ".repeat(usize::from(row.depth)), row.name))
            .collect()
    }

    #[test]
    fn the_tree_lists_directories_first_and_unfolds_what_is_open() {
        let browsed = browsed();
        assert_eq!(
            names(&browsed, &BTreeSet::new(), ""),
            ["dir/", "big-a", "big-b", "copy.txt", "pack.zip"]
        );
        let open = BTreeSet::from([
            Entry::Directory("dir/".to_owned()),
            Entry::File("pack.zip".to_owned()),
        ]);
        assert_eq!(
            names(&browsed, &open, ""),
            [
                "dir/",
                "  Plain.txt",
                "big-a",
                "big-b",
                "copy.txt",
                "pack.zip",
                "  inner/member"
            ]
        );
    }

    #[test]
    fn only_an_archive_with_recorded_contents_folds() {
        let rows = browsed().rows(&BTreeSet::new(), "");
        let folds: Vec<(&str, Fold, Option<usize>)> = rows
            .iter()
            .map(|row| (row.name.as_str(), row.fold, row.files))
            .collect();
        assert_eq!(
            folds,
            [
                ("dir/", Fold::Closed, Some(1)),
                ("big-a", Fold::Leaf, None),
                ("big-b", Fold::Leaf, None),
                ("copy.txt", Fold::Leaf, None),
                ("pack.zip", Fold::Closed, Some(1)),
            ]
        );
    }

    #[test]
    fn a_filter_lists_the_files_whose_name_contains_it_whatever_its_case() {
        assert_eq!(
            names(&browsed(), &BTreeSet::new(), "plain"),
            ["dir/Plain.txt"]
        );
    }

    #[test]
    fn duplicate_groups_are_listed_by_the_space_they_free() {
        let browsed = browsed();
        let groups: Vec<(u64, &[String])> = browsed
            .duplicates
            .iter()
            .map(|group| (group.reclaimable(), group.names.as_slice()))
            .collect();
        assert_eq!(
            groups,
            [
                (100, ["big-a".to_owned(), "big-b".to_owned()].as_slice()),
                (
                    3,
                    ["copy.txt".to_owned(), "dir/Plain.txt".to_owned()].as_slice()
                ),
            ]
        );
        assert_eq!(browsed.reclaimable(), 103);
        assert_eq!(browsed.duplicate_rows.len(), 6);
    }

    #[test]
    fn the_duplicate_after_the_last_of_a_group_is_its_first() {
        let browsed = browsed();
        assert_eq!(browsed.duplicate_after("copy.txt"), Some("dir/Plain.txt"));
        assert_eq!(browsed.duplicate_after("dir/Plain.txt"), Some("copy.txt"));
        assert_eq!(browsed.duplicate_after("pack.zip"), None);
    }

    #[test]
    fn an_entry_is_detailed_by_what_is_recorded_for_it() {
        let browsed = browsed();
        let file = Entry::File("copy.txt".to_owned());
        assert!(matches!(
            browsed.detail(&file),
            Some(Detail::File { duplicates: Some(group), .. }) if group.names.len() == 2
        ));
        let member = Entry::Member {
            archive: "pack.zip".to_owned(),
            name: "inner/member".to_owned(),
        };
        assert!(matches!(
            browsed.detail(&member),
            Some(Detail::Member { fingerprint, .. }) if fingerprint.stamp.size == 9
        ));
        let directory = Entry::Directory("dir/".to_owned());
        assert!(matches!(
            browsed.detail(&directory),
            Some(Detail::Directory { directory, .. }) if directory.recorded == 1
        ));
        assert!(browsed.detail(&Entry::File("gone".to_owned())).is_none());
    }

    #[test]
    fn an_entry_is_listed_under_its_directory_or_its_archive() {
        let directory = |path: &str| Some(Entry::Directory(path.to_owned()));
        assert_eq!(
            Entry::File("a/b/one".to_owned()).parent(),
            directory("a/b/")
        );
        assert_eq!(
            Entry::Directory("a/b/".to_owned()).parent(),
            directory("a/")
        );
        assert_eq!(Entry::Directory("a/".to_owned()).parent(), None);
        assert_eq!(Entry::File("one".to_owned()).parent(), None);
        let member = Entry::Member {
            archive: "a/pack.zip".to_owned(),
            name: "inner".to_owned(),
        };
        assert_eq!(member.parent(), Some(Entry::File("a/pack.zip".to_owned())));
        assert_eq!(
            Entry::enclosing("a/b/one").collect::<Vec<_>>(),
            [
                Entry::Directory("a/".to_owned()),
                Entry::Directory("a/b/".to_owned())
            ]
        );
    }

    #[test]
    fn a_size_is_shown_in_binary_units() {
        assert_eq!(bytes(1536), "1.5 KiB");
    }
}
