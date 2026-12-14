use std::ffi::OsStr;
use std::path::Path;

use tempfile::{Builder, TempDir, TempPath};

use crate::archive::{Error, Result};

const SUFFIX: &str = ".tmp";

/// # Errors
/// Returns an error if the directory cannot be created in `parent`.
pub fn dir(parent: &Path, name: &OsStr, prefix: &str) -> Result<TempDir> {
    let mut suffix = name.to_owned();
    suffix.push(SUFFIX);
    Builder::new()
        .prefix(prefix)
        .suffix(&suffix)
        .tempdir_in(parent)
        .map_err(|source| Error::TempDirIn {
            parent: parent.to_owned(),
            source,
        })
}

/// # Errors
/// Returns an error if the file cannot be created in `parent`.
pub fn file(parent: &Path, name: &OsStr, prefix: &str) -> Result<TempPath> {
    let mut suffix = name.to_owned();
    suffix.push(SUFFIX);
    let file = Builder::new()
        .prefix(prefix)
        .suffix(&suffix)
        .tempfile_in(parent)
        .map_err(|source| Error::TempFileIn {
            parent: parent.to_owned(),
            source,
        })?;
    Ok(file.into_temp_path())
}
