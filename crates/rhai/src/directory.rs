//! Directories and what is in them.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

/// Directories, which a path names.
#[export_module]
pub mod functions {
    use std::fs;
    use std::io;

    use rhai::Array;
    use walkdir::WalkDir;

    use crate::error::Error;
    use crate::path::text;

    /// Creates the directory with its parents; fine if it exists.
    #[rhai_fn(return_raw)]
    pub fn create(path: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(fs::create_dir_all(path).map_err(Error::path("creating", path))?)
    }

    /// The paths in the directory, sorted.
    #[rhai_fn(return_raw)]
    pub fn list(path: &str) -> Result<Array, Box<EvalAltResult>> {
        let mut entries = fs::read_dir(path)
            .map_err(Error::path("listing", path))?
            .map(|entry| text(entry.map_err(Error::path("listing", path))?.path()))
            .collect::<Result<Vec<_>, _>>()?;
        entries.sort_unstable();
        Ok(entries.into_iter().map(Dynamic::from).collect())
    }

    /// Every path under the directory, sorted by name, each directory before what is in it.
    #[rhai_fn(return_raw)]
    pub fn walk(path: &str) -> Result<Array, Box<EvalAltResult>> {
        Ok(WalkDir::new(path)
            .min_depth(1)
            .sort_by_file_name()
            .into_iter()
            .map(|entry| Ok(Dynamic::from(text(entry?.into_path())?)))
            .collect::<Result<_, Error>>()?)
    }

    /// The paths that match, such as "/etc/*.conf".
    #[rhai_fn(return_raw)]
    pub fn glob(pattern: &str) -> Result<Array, Box<EvalAltResult>> {
        Ok(glob::glob(pattern)
            .map_err(|source| Error::Pattern {
                pattern: pattern.to_owned(),
                source,
            })?
            .map(|found| {
                let found = found.map_err(|error| {
                    let path = error.path().to_owned();
                    Error::path("listing", path)(error.into())
                })?;
                Ok(Dynamic::from(text(found)?))
            })
            .collect::<Result<_, Error>>()?)
    }

    /// Deletes the directory and all that is in it; throws for a file or symlink; nothing there
    /// is already deleted.
    #[rhai_fn(return_raw)]
    pub fn delete(path: &str) -> Result<(), Box<EvalAltResult>> {
        match fs::symlink_metadata(path) {
            // `remove_dir_all` would delete a symlink without a word.
            Ok(metadata) if !metadata.is_dir() => Err(Error::NotADirectory(path.to_owned()).into()),
            Ok(_) => Ok(fs::remove_dir_all(path).map_err(Error::path("deleting", path))?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(Error::path("inspecting", path)(error).into()),
        }
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
