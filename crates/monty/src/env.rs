//! Changing the environment. Scripts read it with `os.environ`.

use monty_types::{CallArgs, MontyObject};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Variable {
    name: String,
    value: String,
}

pub fn set(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Variable { name, value } = arguments::read(arguments)?;
    if name.is_empty() || name.contains(['=', '\0']) {
        return Err(Error::VariableName(name));
    }
    if value.contains('\0') {
        return Err(Error::VariableValue(name));
    }
    machine.environment.0.insert(name.into(), value.into());
    Ok(MontyObject::none())
}
