//! The machine the script runs on.

use std::env::consts;
use std::thread;

use monty_types::{CallArgs, MontyObject};
use nix::unistd;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

pub fn name(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    let name = unistd::gethostname().map_err(|source| Error::Lookup {
        what: "the hostname".to_owned(),
        source: source.into(),
    })?;
    name.into_string()
        .map(MontyObject::string)
        .map_err(|_| Error::HostnameEncoding)
}

/// The operating system, such as "linux" or "macos".
pub fn os(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    Ok(MontyObject::string(consts::OS))
}

/// How many threads can run at once.
pub fn cpus(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    let cpus = thread::available_parallelism().map_err(|source| Error::Lookup {
        what: "the number of CPUs".to_owned(),
        source,
    })?;
    Ok(MontyObject::int(
        i64::try_from(cpus.get()).unwrap_or(i64::MAX),
    ))
}
