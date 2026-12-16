//! Files: their contents, mode and owner.

use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::SystemTime;

use nix::unistd::{Gid, Group, Uid, User};
use rune::runtime::Bytes;
use rune::{ContextError, Module};

use crate::contents::Contents;
use crate::error::Error;

const PERMISSION_BITS: u32 = 0o7777;
/// What the umask is taken from for a new file.
const NEW_FILE_MODE: u32 = 0o666;

#[rune::function]
fn read(path: &str) -> Result<String, Error> {
    fs::read_to_string(path).map_err(Error::path("reading", path))
}

#[rune::function]
fn read_bytes(path: &str) -> Result<Bytes, Error> {
    let contents = fs::read(path).map_err(Error::path("reading", path))?;
    Ok(Bytes::try_from(contents)?)
}

#[rune::function]
fn write(path: &str, contents: Contents) -> Result<(), Error> {
    fs::write(path, contents.0).map_err(Error::path("writing", path))
}

/// Replaces the file in one step, keeping the mode of the one it replaces.
#[rune::function]
fn write_atomic(path: &str, Contents(contents): Contents) -> Result<(), Error> {
    let directory = Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut replacement = tempfile::Builder::new()
        .permissions(Permissions::from_mode(NEW_FILE_MODE))
        .tempfile_in(directory)
        .map_err(Error::path("writing", path))?;
    match fs::metadata(path) {
        Ok(existing) => replacement
            .as_file()
            .set_permissions(existing.permissions()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
    .and_then(|()| replacement.write_all(&contents))
    .and_then(|()| replacement.as_file().sync_all())
    .and_then(|()| replacement.persist(path).map_err(|error| error.error))
    .map_err(Error::path("writing", path))?;
    Ok(())
}

#[rune::function]
fn copy(from: &str, to: &str) -> Result<(), Error> {
    fs::copy(from, to).map_err(|source| Error::Copy {
        from: from.into(),
        to: to.into(),
        source,
    })?;
    Ok(())
}

#[rune::function]
fn touch(path: &str) -> Result<(), Error> {
    File::options()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()))
        .map_err(Error::path("touching", path))
}

#[rune::function]
fn delete(path: &str) -> Result<(), Error> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(Error::path("deleting", path)(error))
        }
        _ => Ok(()),
    }
}

#[rune::function]
fn mode(path: &str) -> Result<i64, Error> {
    let metadata = fs::metadata(path).map_err(Error::path("inspecting", path))?;
    Ok((metadata.mode() & PERMISSION_BITS).into())
}

#[rune::function]
fn set_mode(path: &str, mode: i64) -> Result<(), Error> {
    let bits = u32::try_from(mode)
        .ok()
        .filter(|bits| bits & !PERMISSION_BITS == 0)
        .ok_or(Error::Mode(mode))?;
    fs::set_permissions(path, Permissions::from_mode(bits))
        .map_err(Error::path("setting the mode of", path))
}

/// The owner's name, or their number when no user has it.
#[rune::function]
fn owner(path: &str) -> Result<String, Error> {
    let uid = fs::metadata(path)
        .map_err(Error::path("inspecting", path))?
        .uid();
    let user = User::from_uid(Uid::from_raw(uid)).map_err(|source| Error::Lookup {
        what: format!("user {uid}"),
        source: source.into(),
    })?;
    Ok(user.map_or_else(|| uid.to_string(), |user| user.name))
}

/// The group's name, or its number when no group has it.
#[rune::function]
fn group(path: &str) -> Result<String, Error> {
    let gid = fs::metadata(path)
        .map_err(Error::path("inspecting", path))?
        .gid();
    let group = Group::from_gid(Gid::from_raw(gid)).map_err(|source| Error::Lookup {
        what: format!("group {gid}"),
        source: source.into(),
    })?;
    Ok(group.map_or_else(|| gid.to_string(), |group| group.name))
}

/// Files.
// Not `file`, which a script resolves to the `file!` macro.
#[rune::module(::files)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(read)?;
    module.function_meta(read_bytes)?;
    module.function_meta(write)?;
    module.function_meta(write_atomic)?;
    module.function_meta(copy)?;
    module.function_meta(touch)?;
    module.function_meta(delete)?;
    module.function_meta(mode)?;
    module.function_meta(set_mode)?;
    module.function_meta(owner)?;
    module.function_meta(group)?;
    Ok(module)
}
