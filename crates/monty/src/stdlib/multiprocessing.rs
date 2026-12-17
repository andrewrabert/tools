//! Python's `multiprocessing`, as far as it is about the machine.

use monty_types::{CallArgs, MontyObject};
use nix::libc::{_SC_NPROCESSORS_ONLN, sysconf};

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

pub fn cpu_count(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    // SAFETY: it takes a number and gives one.
    match unsafe { sysconf(_SC_NPROCESSORS_ONLN) } {
        count if count > 0 => Ok(MontyObject::int(count)),
        _ => Err(Error::CpuCount),
    }
}
