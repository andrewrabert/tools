//! Python's `getpass`.

use std::fs::File;
use std::io::{self, Write};

use monty_types::{CallArgs, MontyObject};
use nix::unistd::{Uid, User};
use rpassword::ConfigBuilder;
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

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

/// What is typed at the terminal after the prompt, without showing it.
pub fn getpass(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Getpass {
        prompt, echo_char, ..
    } = arguments::read(arguments)?;
    let prompt = prompt.as_deref().unwrap_or("Password: ");
    // What the script printed so far comes before the prompt, which is not on stdout.
    io::stdout().flush().map_err(Error::Password)?;
    if File::open("/dev/tty").is_err() {
        return read_stdin(prompt).map_err(Error::Password);
    }
    let config = echo_char.map_or_else(ConfigBuilder::new, |shown| {
        ConfigBuilder::new().password_feedback_mask(shown)
    });
    rpassword::prompt_password_with_config(prompt, config.build())
        .map(MontyObject::string)
        .map_err(Error::Password)
}

/// What Python does without a terminal: warn, and read a line of stdin.
fn read_stdin(prompt: &str) -> io::Result<MontyObject> {
    let mut stderr = io::stderr();
    writeln!(
        stderr,
        "GetPassWarning: Can not control echo on the terminal."
    )?;
    writeln!(stderr, "Warning: Password input may be echoed.")?;
    write!(stderr, "{prompt}")?;
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(MontyObject::string(
        line.strip_suffix('\n').unwrap_or(&line),
    ))
}

/// The user's name, which the environment can override.
pub fn getuser(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    let name = USER_VARIABLES
        .iter()
        .filter_map(|variable| machine.environment.get(variable)?.to_str())
        .find(|name| !name.is_empty());
    if let Some(name) = name {
        return Ok(MontyObject::string(name));
    }
    let uid = Uid::current();
    User::from_uid(uid)
        .map_err(Error::lookup(format!("user {uid}")))?
        .map(|user| MontyObject::string(user.name))
        .ok_or_else(|| Error::NoUser(uid.to_string()))
}
