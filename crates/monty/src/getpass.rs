//! Python's `getpass` module, which Monty lacks.

use std::io::{self, Write};

use monty_types::{CallArgs, MontyObject, MontyUuid};
use rpassword::ConfigBuilder;
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::error::Error;
use crate::machine::Machine;
use crate::{arguments, user};

pub const NAME: &str = "getpass";
const GETPASS: &str = "getpass.getpass";
const GETUSER: &str = "getpass.getuser";

/// The variables that name the user, the first that is set taking precedence.
const USER_VARIABLES: [&str; 4] = ["LOGNAME", "USER", "LNAME", "USERNAME"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Getpass {
    prompt: Option<String>,
    #[expect(
        dead_code,
        reason = "Python only prompts on the stream if there is no terminal"
    )]
    stream: Option<IgnoredAny>,
    /// Shown for each character typed.
    echo_char: Option<char>,
}

/// The module, as an import gives it.
pub fn module() -> MontyObject {
    MontyObject::module(
        NAME,
        MontyUuid::from_u128(100),
        [("getpass", GETPASS), ("getuser", GETUSER)].map(|(name, function)| {
            (
                MontyObject::string(name),
                MontyObject::function(function, None),
            )
        }),
    )
}

/// Calls the function that `name` is, unless it is not of this module.
pub fn call(
    machine: &mut Machine,
    name: &str,
    arguments: &CallArgs,
) -> Option<Result<MontyObject, Error>> {
    match name {
        GETPASS => Some(getpass(arguments)),
        GETUSER => Some(getuser(machine, arguments)),
        _ => None,
    }
}

/// What is typed at the terminal after the prompt, without showing it.
fn getpass(arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Getpass {
        prompt, echo_char, ..
    } = arguments::read(arguments)?;
    let config = echo_char.map_or_else(ConfigBuilder::new, |shown| {
        ConfigBuilder::new().password_feedback_mask(shown)
    });
    // What the script printed so far comes before the prompt, which is not on stdout.
    io::stdout().flush().map_err(Error::Password)?;
    rpassword::prompt_password_with_config(
        prompt.as_deref().unwrap_or("Password: "),
        config.build(),
    )
    .map(MontyObject::string)
    .map_err(Error::Password)
}

/// The user's name, which the environment can override.
fn getuser(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let name = USER_VARIABLES
        .iter()
        .filter_map(|variable| machine.environment.get(variable)?.to_str())
        .find(|name| !name.is_empty());
    match name {
        Some(name) => {
            arguments::none(arguments)?;
            Ok(MontyObject::string(name))
        }
        None => user::name(machine, arguments),
    }
}
