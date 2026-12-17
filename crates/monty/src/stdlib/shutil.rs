//! Python's `shutil`.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};

use monty_types::{CallArgs, MontyObject};
use nix::libc::EISDIR;
use nix::unistd::{AccessFlags, access};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

/// Where programs are when PATH is not set, as `os.defpath` has it.
const DEFAULT_PATH: &str = "/bin:/usr/bin";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Copyfile {
    src: PathBuf,
    dst: PathBuf,
    follow_symlinks: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rmtree {
    path: PathBuf,
    ignore_errors: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Which {
    cmd: String,
    mode: Option<i32>,
    path: Option<String>,
}

/// Copies the contents, not the mode, giving `dst`.
pub fn copyfile(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Copyfile {
        src,
        dst,
        follow_symlinks,
    } = arguments::read(arguments)?;
    if let (Ok(from), Ok(to)) = (fs::metadata(&src), fs::metadata(&dst))
        && (from.dev(), from.ino()) == (to.dev(), to.ino())
    {
        return Err(Error::SameFile { src, dst });
    }
    if follow_symlinks == Some(false) && src.is_symlink() {
        let target = fs::read_link(&src).map_err(Error::path(&src))?;
        symlink(target, &dst).map_err(Error::path(&dst))?;
    } else {
        if src.is_dir() {
            return Err(Error::path(src)(io::Error::from_raw_os_error(EISDIR)));
        }
        let mut from = File::open(&src).map_err(Error::path(&src))?;
        File::create(&dst)
            .and_then(|mut to| io::copy(&mut from, &mut to))
            .map_err(Error::path(&dst))?;
    }
    Ok(arguments
        .arg(1)
        .or_else(|| arguments.kwarg("dst"))
        .map_or_else(MontyObject::none, |dst| dst.to_owned()))
}

/// Deletes a directory and all that is in it.
pub fn rmtree(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Rmtree {
        path,
        ignore_errors,
    } = arguments::read(arguments)?;
    let removed = if path.is_symlink() {
        Err(Error::RmtreeSymlink)
    } else {
        fs::remove_dir_all(&path).map_err(Error::path(path))
    };
    if ignore_errors != Some(true) {
        removed?;
    }
    Ok(MontyObject::none())
}

/// The path of a program, or None.
pub fn which(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Which { cmd, mode, path } = arguments::read(arguments)?;
    let mode = mode.map_or(AccessFlags::X_OK, AccessFlags::from_bits_truncate);
    let is_found = |path: &Path| access(path, mode).is_ok() && !path.is_dir();
    if cmd.contains('/') {
        return Ok(if is_found(cmd.as_ref()) {
            MontyObject::string(cmd)
        } else {
            MontyObject::none()
        });
    }
    let path = match (path, machine.environment.get("PATH")) {
        (Some(path), _) => path,
        (None, Some(path)) => path.to_string_lossy().into_owned(),
        (None, None) => DEFAULT_PATH.to_owned(),
    };
    if path.is_empty() {
        return Ok(MontyObject::none());
    }
    let mut seen = HashSet::new();
    Ok(path
        .split(':')
        .filter(|directory| seen.insert(*directory))
        .map(|directory| Path::new(directory).join(&cmd))
        .find(|program| is_found(program))
        .map_or_else(MontyObject::none, |program| {
            MontyObject::string(program.to_string_lossy())
        }))
}
