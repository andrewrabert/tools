//! The `bertbox` module that scripts import.

use monty_types::{CallArgs, MontyObject, MontyUuid};

use crate::error::Error;
use crate::machine::Machine;
use crate::{cli, directory, env, files, host, process, symlink, user};

pub const NAME: &str = "bertbox";

/// The function that a script awaits; all others are done when they return.
pub const PROCESS_RUN: &str = "process.run";

type Function = fn(&mut Machine, &CallArgs) -> Result<MontyObject, Error>;

const MODULES: [(&str, &[(&str, Function)]); 8] = [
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
    (
        "directory",
        &[
            ("delete", directory::delete),
            ("temporary", directory::temporary),
        ],
    ),
    ("env", &[("set", env::set)]),
    (
        "files",
        &[
            ("copy", files::copy),
            ("group", files::group),
            ("mode", files::mode),
            ("owner", files::owner),
            ("set_mode", files::set_mode),
            ("touch", files::touch),
            ("write_atomic", files::write_atomic),
        ],
    ),
    (
        "host",
        &[("cpus", host::cpus), ("name", host::name), ("os", host::os)],
    ),
    (
        "process",
        &[
            ("find", process::find),
            ("this_script", process::this_script),
        ],
    ),
    (
        "symlink",
        &[("create", symlink::create), ("target", symlink::target)],
    ),
    (
        "user",
        &[
            ("groups", user::groups),
            ("home", user::home),
            ("id", user::id),
            ("name", user::name),
        ],
    ),
];

/// The module, as an import gives it.
pub fn module() -> MontyObject {
    let modules = (2..).zip(MODULES).map(|(id, (module, functions))| {
        let mut attributes: Vec<_> = functions
            .iter()
            .map(|(function, _)| {
                (
                    MontyObject::string(*function),
                    MontyObject::function(format!("{module}.{function}"), None),
                )
            })
            .collect();
        if module == "process" {
            attributes.push((
                MontyObject::string("run"),
                MontyObject::async_function(PROCESS_RUN, None),
            ));
            attributes
                .extend(process::OUTPUTS.map(|(name, output)| {
                    (MontyObject::string(name), MontyObject::string(output))
                }));
        }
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

/// Calls the function that `name` is, such as `files.copy`.
pub fn call(machine: &mut Machine, name: &str, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let function = name.split_once('.').and_then(|(module, function)| {
        let (_, functions) = MODULES.iter().find(|(name, _)| *name == module)?;
        functions.iter().find(|(name, _)| *name == function)
    });
    match function {
        Some((_, function)) => function(machine, arguments),
        None => Err(Error::Arguments(format!("there is no function {name}"))),
    }
}
