//! Symbolic links.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use rune::{ContextError, Module};

use crate::error::Error;
use crate::path::text;

#[rune::function]
fn create(path: &str, target: &str) -> Result<(), Error> {
    symlink(target, path).map_err(|source| Error::Symlink {
        path: path.into(),
        source,
    })
}

/// Puts the symlink in place of the file or symlink at `path` in one step.
#[rune::function]
fn replace(path: &str, target: &str) -> Result<(), Error> {
    let directory = Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    tempfile::Builder::new()
        .make_in(directory, |temporary| symlink(target, temporary))
        .and_then(|link| link.persist(path).map_err(|error| error.error))
        .map_err(|source| Error::Symlink {
            path: path.into(),
            source,
        })
}

#[rune::function]
fn target(path: &str) -> Result<String, Error> {
    text(fs::read_link(path).map_err(Error::path("reading the symlink", path))?)
}

#[rune::function]
fn resolve(path: &str) -> Result<String, Error> {
    text(fs::canonicalize(path).map_err(Error::path("resolving", path))?)
}

/// Symbolic links.
#[rune::module(::symlink)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(create)?;
    module.function_meta(replace)?;
    module.function_meta(target)?;
    module.function_meta(resolve)?;
    Ok(module)
}
