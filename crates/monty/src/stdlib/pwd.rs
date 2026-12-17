//! Python's `pwd`.

use monty_types::{CallArgs, MontyObject};
use nix::unistd::{Uid, User};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ById {
    uid: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ByName {
    name: String,
}

pub fn getpwuid(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let ById { uid } = arguments::read(arguments)?;
    User::from_uid(Uid::from_raw(uid))
        .map_err(Error::lookup(format!("user {uid}")))?
        .map(struct_passwd)
        .ok_or_else(|| Error::NoEntry(format!("getpwuid(): uid not found: {uid}")))
}

pub fn getpwnam(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let ByName { name } = arguments::read(arguments)?;
    User::from_name(&name)
        .map_err(Error::lookup(format!("user {name}")))?
        .map(struct_passwd)
        .ok_or_else(|| Error::NoEntry(format!("getpwnam(): name not found: '{name}'")))
}

fn struct_passwd(user: User) -> MontyObject {
    MontyObject::named_tuple(
        "pwd.struct_passwd",
        [
            "pw_name",
            "pw_passwd",
            "pw_uid",
            "pw_gid",
            "pw_gecos",
            "pw_dir",
            "pw_shell",
        ],
        [
            MontyObject::string(user.name),
            MontyObject::string(user.passwd.to_string_lossy()),
            MontyObject::int(user.uid.as_raw().into()),
            MontyObject::int(user.gid.as_raw().into()),
            MontyObject::string(user.gecos.to_string_lossy()),
            MontyObject::string(user.dir.to_string_lossy()),
            MontyObject::string(user.shell.to_string_lossy()),
        ],
    )
}
