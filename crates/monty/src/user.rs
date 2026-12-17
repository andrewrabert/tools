//! Users and their groups.

use std::ffi::CString;

use monty_types::{CallArgs, MontyObject};
use nix::unistd::{Group, Uid, User, getgrouplist};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::filesystem::python_path;
use crate::machine::Machine;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Groups {
    name: String,
}

fn current() -> Result<User, Error> {
    let uid = Uid::current();
    User::from_uid(uid)
        .map_err(|source| Error::Lookup {
            what: format!("user {uid}"),
            source: source.into(),
        })?
        .ok_or_else(|| Error::NoUser(uid.to_string()))
}

pub fn name(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    Ok(MontyObject::string(current()?.name))
}

/// What HOME is, or else the home directory the user was given.
pub fn home(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    match machine.environment.get("HOME") {
        Some(home) if !home.is_empty() => python_path(home.into()),
        _ => python_path(current()?.dir),
    }
}

/// The names of the groups the user is in, their primary group included.
pub fn groups(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Groups { name } = arguments::read(arguments)?;
    let failed = |source: nix::Error| Error::Lookup {
        what: format!("the groups of {name}"),
        source: source.into(),
    };
    let user = User::from_name(&name)
        .map_err(failed)?
        .ok_or_else(|| Error::NoUser(name.clone()))?;
    let c_name = CString::new(name.as_str()).map_err(|_| failed(nix::Error::EINVAL))?;
    let groups = getgrouplist(&c_name, user.gid)
        .map_err(failed)?
        .into_iter()
        .map(|gid| {
            let group = Group::from_gid(gid).map_err(failed)?;
            Ok(MontyObject::string(
                group.map_or_else(|| gid.to_string(), |group| group.name),
            ))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(MontyObject::set(groups))
}

/// The user's number.
pub fn id(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    Ok(MontyObject::int(Uid::current().as_raw().into()))
}
