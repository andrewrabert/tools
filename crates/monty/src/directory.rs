//! Directories, beyond what `pathlib` does.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use monty_types::{CallArgs, MontyObject};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::filesystem::python_path;
use crate::machine::Machine;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    path: PathBuf,
}

/// Deletes a directory and all that is in it; nothing there is fine.
pub fn delete(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Delete { path } = arguments::read(arguments)?;
    match fs::remove_dir_all(&path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(Error::path(path)(error)),
        _ => Ok(MontyObject::none()),
    }
}

/// An empty directory, which the script is to delete.
pub fn temporary(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    let directory = tempfile::tempdir().map_err(Error::Temporary)?;
    python_path(directory.keep())
}
