//! Python's `grp`.

use monty_types::{CallArgs, MontyObject};
use nix::unistd::{Gid, Group};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ById {
    id: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ByName {
    name: String,
}

pub fn getgrgid(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let ById { id } = arguments::read(arguments)?;
    Group::from_gid(Gid::from_raw(id))
        .map_err(Error::lookup(format!("group {id}")))?
        .map(struct_group)
        .ok_or_else(|| Error::NoEntry(format!("getgrgid(): gid not found: {id}")))
}

pub fn getgrnam(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let ByName { name } = arguments::read(arguments)?;
    Group::from_name(&name)
        .map_err(Error::lookup(format!("group {name}")))?
        .map(struct_group)
        .ok_or_else(|| Error::NoEntry(format!("getgrnam(): name not found: '{name}'")))
}

#[cfg(not(target_os = "android"))]
pub fn getgrall(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    use nix::libc::{endgrent, getgrent, setgrent};

    arguments::none(arguments)?;
    let mut groups = Vec::new();
    // SAFETY: a script runs on one thread, and each entry is copied before the next is asked for.
    unsafe {
        setgrent();
        while let Some(group) = getgrent().as_ref() {
            groups.push(struct_group(group.into()));
        }
        endgrent();
    }
    Ok(MontyObject::list(groups))
}

fn struct_group(group: Group) -> MontyObject {
    MontyObject::named_tuple(
        "grp.struct_group",
        ["gr_name", "gr_passwd", "gr_gid", "gr_mem"],
        [
            MontyObject::string(group.name),
            MontyObject::string(group.passwd.to_string_lossy()),
            MontyObject::int(group.gid.as_raw().into()),
            MontyObject::list(group.mem.into_iter().map(MontyObject::string)),
        ],
    )
}
