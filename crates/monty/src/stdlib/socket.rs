//! Python's `socket`, as far as it is about the machine.

use monty_types::{CallArgs, MontyObject};
use nix::unistd;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

pub fn gethostname(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    unistd::gethostname()
        .map_err(Error::lookup("the hostname".to_owned()))?
        .into_string()
        .map(MontyObject::string)
        .map_err(|_| Error::HostnameEncoding)
}
