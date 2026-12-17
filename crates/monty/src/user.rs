//! The user who runs the script.

use monty_types::{CallArgs, MontyObject};
use nix::unistd::{Uid, User};

use crate::arguments;
use crate::error::Error;
use crate::filesystem::python_path;
use crate::machine::Machine;

/// What HOME is, or else the home directory the user was given.
pub fn home(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    match machine.environment.get("HOME") {
        Some(home) if !home.is_empty() => python_path(home.into()),
        _ => {
            let uid = Uid::current();
            let user = User::from_uid(uid)
                .map_err(Error::lookup(format!("user {uid}")))?
                .ok_or_else(|| Error::NoUser(uid.to_string()))?;
            python_path(user.dir)
        }
    }
}
