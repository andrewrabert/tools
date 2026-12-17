//! Symlinks. `pathlib` in Monty can only tell that something is one.

use std::fs;
use std::os::unix;
use std::path::PathBuf;

use monty_types::{CallArgs, MontyObject};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::filesystem::python_path;
use crate::machine::Machine;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    path: PathBuf,
    target: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    path: PathBuf,
}

pub fn create(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Create { path, target } = arguments::read(arguments)?;
    unix::fs::symlink(target, &path).map_err(Error::path(path))?;
    Ok(MontyObject::none())
}

/// What the symlink says, followed or not.
pub fn target(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Target { path } = arguments::read(arguments)?;
    python_path(fs::read_link(&path).map_err(Error::path(path))?)
}
