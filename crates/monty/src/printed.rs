//! What a program prints.

use std::borrow::Cow;
use std::io::{self, Write};

use monty_types::{ExcType, MontyException, PrintWriterCallback};

/// Prints on this process's own stdout and stderr. A failed write, such as to a closed pipe, raises
/// `OSError` in the program.
pub struct Printed;

impl PrintWriterCallback for Printed {
    fn stdout_write(&mut self, output: Cow<'_, str>) -> Result<(), MontyException> {
        io::stdout()
            .write_all(output.as_bytes())
            .map_err(|error| os_error(&error))
    }

    fn stdout_push(&mut self, end: char) -> Result<(), MontyException> {
        write!(io::stdout(), "{end}").map_err(|error| os_error(&error))
    }

    fn stderr_write(&mut self, output: Cow<'_, str>) -> Result<(), MontyException> {
        io::stderr()
            .write_all(output.as_bytes())
            .map_err(|error| os_error(&error))
    }

    fn stderr_push(&mut self, end: char) -> Result<(), MontyException> {
        write!(io::stderr(), "{end}").map_err(|error| os_error(&error))
    }
}

fn os_error(error: &io::Error) -> MontyException {
    MontyException::new(ExcType::OSError, Some(error.to_string()))
}
