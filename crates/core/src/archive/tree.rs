use std::fs;
use std::path::{Path, PathBuf};

use crate::archive::{Error, Result};

/// # Errors
/// Returns an error if `root` or a directory under it cannot be read.
pub fn paths(root: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = vec![root.to_owned()];
    let mut stack = Vec::new();
    let metadata = fs::symlink_metadata(root).map_err(|source| Error::Read {
        path: root.to_owned(),
        source,
    })?;
    if metadata.is_dir() {
        stack.push(root.to_owned());
    }
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|source| Error::List {
            path: dir.clone(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| Error::List {
                path: dir.clone(),
                source,
            })?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(|source| Error::Read {
                path: path.clone(),
                source,
            })?;
            if file_type.is_dir() {
                stack.push(path.clone());
            }
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}
