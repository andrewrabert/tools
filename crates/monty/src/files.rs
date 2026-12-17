//! Files, beyond what `pathlib` in Monty does.

use std::fs::{self, File, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use monty_types::{CallArgs, MontyObject};
use nix::unistd::{Gid, Group, Uid, User};
use serde::Deserialize;

use crate::arguments::{self, Contents};
use crate::error::Error;
use crate::machine::Machine;

const PERMISSION_BITS: u32 = 0o7777;
/// What the umask is taken from for a new file.
const NEW_FILE_MODE: u32 = 0o666;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Existing {
    path: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Copy {
    source: PathBuf,
    target: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetMode {
    path: PathBuf,
    mode: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteAtomic {
    path: PathBuf,
    contents: Contents,
}

/// Copies the contents, not the mode.
pub fn copy(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Copy { source, target } = arguments::read(arguments)?;
    let mut from = File::open(&source).map_err(Error::path(source))?;
    File::create(&target)
        .and_then(|mut to| std::io::copy(&mut from, &mut to))
        .map_err(Error::path(target))?;
    Ok(MontyObject::none())
}

pub fn mode(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Existing { path } = arguments::read(arguments)?;
    let metadata = fs::metadata(&path).map_err(Error::path(path))?;
    Ok(MontyObject::int((metadata.mode() & PERMISSION_BITS).into()))
}

pub fn set_mode(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let SetMode { path, mode } = arguments::read(arguments)?;
    if mode & !PERMISSION_BITS != 0 {
        return Err(Error::Mode(mode));
    }
    fs::set_permissions(&path, Permissions::from_mode(mode)).map_err(Error::path(path))?;
    Ok(MontyObject::none())
}

/// The owner's name, or their number when no user has it.
pub fn owner(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Existing { path } = arguments::read(arguments)?;
    let uid = fs::metadata(&path).map_err(Error::path(path))?.uid();
    let user = User::from_uid(Uid::from_raw(uid)).map_err(|source| Error::Lookup {
        what: format!("user {uid}"),
        source: source.into(),
    })?;
    Ok(MontyObject::string(
        user.map_or_else(|| uid.to_string(), |user| user.name),
    ))
}

/// The group's name, or its number when no group has it.
pub fn group(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Existing { path } = arguments::read(arguments)?;
    let gid = fs::metadata(&path).map_err(Error::path(path))?.gid();
    let group = Group::from_gid(Gid::from_raw(gid)).map_err(|source| Error::Lookup {
        what: format!("group {gid}"),
        source: source.into(),
    })?;
    Ok(MontyObject::string(
        group.map_or_else(|| gid.to_string(), |group| group.name),
    ))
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

/// Replaces the file in one step, keeping the mode of the one it replaces.
pub fn write_atomic(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let WriteAtomic {
        path,
        contents: Contents(contents),
    } = arguments::read(arguments)?;
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut replacement = tempfile::Builder::new()
        .permissions(Permissions::from_mode(NEW_FILE_MODE))
        .tempfile_in(directory)
        .map_err(Error::path(&path))?;
    match fs::metadata(&path) {
        Ok(existing) => replacement
            .as_file()
            .set_permissions(existing.permissions()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
    .and_then(|()| replacement.write_all(&contents))
    .and_then(|()| replacement.as_file().sync_all())
    .and_then(|()| replacement.persist(&path).map_err(|error| error.error))
    .map_err(Error::path(path))?;
    Ok(MontyObject::none())
}
