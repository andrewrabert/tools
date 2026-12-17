//! What `uuid.py` gets random UUIDs from.

use monty_types::{CallArgs, MontyObject};
use uuid::Uuid;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

pub fn uuid4(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    Ok(MontyObject::string(Uuid::new_v4()))
}
