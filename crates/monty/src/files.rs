//! Files, beyond what `pathlib` in Monty does.

use std::fs::{self, File, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::SystemTime;

use monty_types::{CallArgs, MontyObject};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

const PERMISSION_BITS: u32 = 0o7777;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Existing {
    path: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetMode {
    path: PathBuf,
    mode: u32,
}

pub fn set_mode(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let SetMode { path, mode } = arguments::read(arguments)?;
    if mode & !PERMISSION_BITS != 0 {
        return Err(Error::Mode(mode));
    }
    fs::set_permissions(&path, Permissions::from_mode(mode)).map_err(Error::path(path))?;
    Ok(MontyObject::none())
}

pub fn touch(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Existing { path } = arguments::read(arguments)?;
    File::options()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|file| file.set_modified(SystemTime::now()))
        .map_err(Error::path(path))?;
    Ok(MontyObject::none())
}
