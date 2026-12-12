use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use anyhow::Result;

use super::Rename;
use crate::walk;

/// Renames that give every name colliding case-insensitively with a sibling a numbered suffix,
/// leaving the first of each group, by byte order, as it is. Deepest first, so renaming one
/// never moves another.
pub(super) fn plan(root: &Path) -> Result<Vec<Rename>> {
    let mut siblings: BTreeMap<(PathBuf, FoldedName), Vec<OsString>> = BTreeMap::new();
    for entry in walk::entries(root) {
        let entry = entry?;
        if entry.depth() == 0 {
            continue;
        }
        let Some(parent) = entry.path().parent() else {
            continue;
        };
        siblings
            .entry((parent.to_path_buf(), FoldedName::of(entry.file_name())))
            .or_default()
            .push(entry.file_name().to_owned());
    }
    let mut taken: HashSet<(PathBuf, FoldedName)> = siblings.keys().cloned().collect();
    let mut renames = Vec::new();
    for ((parent, _), mut names) in siblings {
        if names.len() < 2 {
            continue;
        }
        names.sort();
        for name in &names[1..] {
            let to = (1..=u32::MAX)
                .map(|number| numbered(name, number))
                .find(|candidate| taken.insert((parent.clone(), FoldedName::of(candidate))))
                .expect("some number is free");
            renames.push(Rename {
                from: parent.join(name),
                to: parent.join(to),
            });
        }
    }
    renames.sort_by(|a, b| {
        b.from
            .components()
            .count()
            .cmp(&a.from.components().count())
            .then_with(|| a.from.cmp(&b.from))
    });
    Ok(renames)
}

/// A file name as a case-insensitive filesystem compares it: two names collide when their
/// `FoldedName`s are equal.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct FoldedName(String);

impl FoldedName {
    fn of(name: &OsStr) -> Self {
        Self(name.to_string_lossy().to_lowercase())
    }
}

/// `name` with ` (number)` before its extension.
fn numbered(name: &OsStr, number: u32) -> OsString {
    let path = Path::new(name);
    let mut numbered = path.file_stem().unwrap_or(name).to_owned();
    numbered.push(format!(" ({number})"));
    if let Some(extension) = path.extension() {
        numbered.push(".");
        numbered.push(extension);
    }
    numbered
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn numbers_all_but_the_first_and_skips_taken_names() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["a.txt", "A.txt", "A (1).TXT", "b"] {
            fs::write(temp.path().join(name), "").unwrap();
        }

        let renames = plan(temp.path()).unwrap();
        let pairs: Vec<_> = renames
            .iter()
            .map(|rename| {
                (
                    rename.from.file_name().unwrap().to_str().unwrap(),
                    rename.to.file_name().unwrap().to_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(pairs, [("a.txt", "a (2).txt")]);
    }

    #[test]
    fn numbers_dotfiles_whole() {
        assert_eq!(numbered(OsStr::new(".bashrc"), 1), ".bashrc (1)");
    }
}
