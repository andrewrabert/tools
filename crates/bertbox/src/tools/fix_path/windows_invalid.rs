use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use anyhow::{Result, bail};

use super::{Rename, occupied};
use crate::walk;

const VALID_PUNCTUATION: &[u8] = b" .,-_()[]'";

/// Renames of every file under `root` whose path has a character outside the safe set.
pub(super) fn plan(root: &Path) -> Result<Vec<Rename>> {
    let mut renames = Vec::new();
    let mut claimed = HashSet::new();
    for from in all_files(root)? {
        let to = escape_path(&from)?;
        if to == from {
            continue;
        }
        if occupied(&to) || !claimed.insert(to.clone()) {
            bail!("\"{}\" already exists", to.display());
        }
        renames.push(Rename { from, to });
    }
    Ok(renames)
}

fn all_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in walk::entries(root) {
        let entry = entry?;
        if entry.file_type().is_file() {
            files.push(entry.into_path());
        }
    }
    files.sort();
    Ok(files)
}

fn escape_path(path: &Path) -> Result<PathBuf> {
    let mut escaped = PathBuf::new();
    for component in path.components() {
        let Component::Normal(part) = component else {
            escaped.push(component);
            continue;
        };
        let Some(name) = WindowsName::escape(part) else {
            bail!("unable to escape {}", path.display());
        };
        escaped.push(name.as_str());
    }
    Ok(escaped)
}

/// A file name of only ASCII letters, digits and safe punctuation; never empty, `.` or `..`.
#[derive(Debug, PartialEq, Eq)]
struct WindowsName(String);

impl WindowsName {
    /// The name left of `name` once every character outside the safe set is dropped, or
    /// `None` when what is left is not a usable name.
    fn escape(name: &OsStr) -> Option<Self> {
        let escaped: String = name
            .as_bytes()
            .iter()
            .copied()
            .filter(|byte| byte.is_ascii_alphanumeric() || VALID_PUNCTUATION.contains(byte))
            .map(char::from)
            .collect();
        match escaped.as_str() {
            "" | "." | ".." => None,
            _ => Some(Self(escaped)),
        }
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_unsafe_characters() {
        let name = WindowsName::escape(OsStr::new("a:b?c (1).txt")).unwrap();
        assert_eq!(name.as_str(), "abc (1).txt");
    }

    #[test]
    fn refuses_a_name_left_empty() {
        assert!(escape_path(Path::new("dir/???")).is_err());
        assert_eq!(WindowsName::escape(OsStr::new(":..")), None);
    }
}
