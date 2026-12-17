//! Python's `posix`, which has what is missing from the `os` of Monty.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::RawFd;

use monty_types::{CallArgs, MontyObject};
use nix::libc::{EBADF, EINVAL, SEEK_CUR, SEEK_END, SEEK_SET};
use nix::unistd::Uid;
use serde::Deserialize;

use crate::arguments::{self, Contents};
use crate::error::Error;
use crate::machine::Machine;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    fd: RawFd,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToRead {
    fd: RawFd,
    length: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lseek {
    fd: RawFd,
    position: i64,
    whence: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    fd: RawFd,
    data: Contents,
}

pub fn getuid(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    Ok(MontyObject::int(Uid::current().as_raw().into()))
}

pub fn close(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Open { fd } = arguments::read(arguments)?;
    machine.files.remove(&fd).ok_or_else(not_open)?;
    Ok(MontyObject::none())
}

pub fn fsync(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Open { fd } = arguments::read(arguments)?;
    opened(machine, fd)?.sync_all().map_err(Error::Descriptor)?;
    Ok(MontyObject::none())
}

/// Moves to a position from the start, from where it is, or from the end, giving it from the start.
pub fn lseek(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Lseek {
        fd,
        position,
        whence,
    } = arguments::read(arguments)?;
    let invalid = || Error::Descriptor(io::Error::from_raw_os_error(EINVAL));
    let target = match whence {
        SEEK_SET => SeekFrom::Start(u64::try_from(position).map_err(|_| invalid())?),
        SEEK_CUR => SeekFrom::Current(position),
        SEEK_END => SeekFrom::End(position),
        _ => return Err(invalid()),
    };
    let position = opened(machine, fd)?
        .seek(target)
        .map_err(Error::Descriptor)?;
    Ok(MontyObject::int(
        i64::try_from(position).unwrap_or(i64::MAX),
    ))
}

/// Up to `length` bytes from where the file is, none at its end.
pub fn read(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let ToRead { fd, length } = arguments::read(arguments)?;
    let mut contents = Vec::new();
    opened(machine, fd)?
        .take(length)
        .read_to_end(&mut contents)
        .map_err(Error::Descriptor)?;
    Ok(MontyObject::bytes(contents))
}

/// Writes what the file takes at once, giving how many bytes that was.
pub fn write(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Written {
        fd,
        data: Contents(data),
    } = arguments::read(arguments)?;
    let written = opened(machine, fd)?
        .write(&data)
        .map_err(Error::Descriptor)?;
    Ok(MontyObject::int(i64::try_from(written).unwrap_or(i64::MAX)))
}

fn opened(machine: &mut Machine, fd: RawFd) -> Result<&mut File, Error> {
    machine.files.get_mut(&fd).ok_or_else(not_open)
}

fn not_open() -> Error {
    Error::Descriptor(io::Error::from_raw_os_error(EBADF))
}
