//! The `bertbox` module that scripts import.

use monty_types::{CallArgs, MontyObject, MontyUuid};

use crate::error::Error;
use crate::machine::Machine;
use crate::{cli, env, files, process, symlink, user};

pub const NAME: &str = "bertbox";

type Function = fn(&mut Machine, &CallArgs) -> Result<MontyObject, Error>;

const MODULES: [(&str, &[(&str, Function)]); 6] = [
    (
        "cli",
        &[
            ("command", cli::command),
            ("flag", cli::flag),
            ("option", cli::option),
            ("value", cli::value),
            ("rest", cli::rest),
            ("parse", cli::parse),
        ],
    ),
    ("env", &[("set", env::set)]),
    (
        "files",
        &[("set_mode", files::set_mode), ("touch", files::touch)],
    ),
    ("process", &[("this_script", process::this_script)]),
    (
        "symlink",
        &[("create", symlink::create), ("target", symlink::target)],
    ),
    ("user", &[("home", user::home)]),
];

/// The module, as an import gives it.
pub fn module() -> MontyObject {
    let modules = (2..).zip(MODULES).map(|(id, (module, functions))| {
        let attributes: Vec<_> = functions
            .iter()
            .map(|(function, _)| {
                (
                    MontyObject::string(*function),
                    MontyObject::function(format!("{module}.{function}"), None),
                )
            })
            .collect();
        (
            MontyObject::string(module),
            MontyObject::module(
                format!("{NAME}.{module}"),
                MontyUuid::from_u128(id),
                attributes,
            ),
        )
    });
    MontyObject::module(NAME, MontyUuid::from_u128(1), modules)
}

/// Calls the function that `name` is, such as `files.touch`, unless it is not here.
pub fn call(
    machine: &mut Machine,
    name: &str,
    arguments: &CallArgs,
) -> Option<Result<MontyObject, Error>> {
    let (module, function) = name.split_once('.')?;
    let (_, functions) = MODULES.iter().find(|(name, _)| *name == module)?;
    let (_, function) = functions.iter().find(|(name, _)| *name == function)?;
    Some(function(machine, arguments))
}
