//! Python's `platform`.

use monty_types::{CallArgs, MontyObject};
use nix::sys::utsname::uname;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

/// The name of the operating system, such as "Linux" or "Darwin".
pub fn system(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    if cfg!(target_os = "android") {
        return Ok(MontyObject::string("Android"));
    }
    let uname = uname().map_err(Error::lookup("the operating system".to_owned()))?;
    Ok(MontyObject::string(uname.sysname().to_string_lossy()))
}
