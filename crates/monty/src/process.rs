//! The process that runs the script.

use monty_types::{CallArgs, MontyObject};

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

/// The command that runs this script again, for sudo or env to run with more arguments.
pub fn this_script(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    let rerun = machine.rerun.clone().ok_or(Error::NoScriptFile)?;
    Ok(MontyObject::list(
        rerun.into_iter().map(MontyObject::string),
    ))
}
