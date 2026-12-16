//! Directories and what is in them.

use std::fs;
use std::io;

use rune::{ContextError, Module};
use walkdir::WalkDir;

use crate::error::Error;
use crate::path::text;

#[rune::function]
fn create(path: &str) -> Result<(), Error> {
    fs::create_dir_all(path).map_err(Error::path("creating", path))
}

#[rune::function]
fn list(path: &str) -> Result<Vec<String>, Error> {
    let mut entries = fs::read_dir(path)
        .map_err(Error::path("listing", path))?
        .map(|entry| text(entry.map_err(Error::path("listing", path))?.path()))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_unstable();
    Ok(entries)
}

#[rune::function]
fn walk(path: &str) -> Result<Vec<String>, Error> {
    WalkDir::new(path)
        .min_depth(1)
        .sort_by_file_name()
        .into_iter()
        .map(|entry| text(entry?.into_path()))
        .collect()
}

#[rune::function]
fn glob(pattern: &str) -> Result<Vec<String>, Error> {
    glob::glob(pattern)
        .map_err(|source| Error::Pattern {
            pattern: pattern.to_owned(),
            source,
        })?
        .map(|found| {
            text(found.map_err(|error| {
                let path = error.path().to_owned();
                Error::path("listing", path)(error.into())
            })?)
        })
        .collect()
}

#[rune::function]
fn delete(path: &str) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        // `remove_dir_all` would delete a symlink without a word.
        Ok(metadata) if !metadata.is_dir() => Err(Error::NotADirectory(path.to_owned())),
        Ok(_) => fs::remove_dir_all(path).map_err(Error::path("deleting", path)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Error::path("inspecting", path)(error)),
    }
}

/// Directories.
#[rune::module(::directory)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(create)?;
    module.function_meta(list)?;
    module.function_meta(walk)?;
    module.function_meta(glob)?;
    module.function_meta(delete)?;
    Ok(module)
}
