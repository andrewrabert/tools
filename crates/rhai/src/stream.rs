//! The script's own stdout and stderr.

use std::io::{self, Write};

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

use crate::contents::Contents;
use crate::error::Error;

#[derive(Debug, Clone, Copy)]
pub enum Stream {
    Stdout,
    Stderr,
}

impl Stream {
    /// Writes text through anstream (stripping ANSI styling when not a terminal) and raw bytes
    /// unchanged.
    fn write(self, contents: &Contents) -> Result<(), Error> {
        let mut stream: Box<dyn Write> = match (self, contents) {
            (Self::Stdout, Contents::Text(_)) => Box::new(anstream::stdout()),
            (Self::Stderr, Contents::Text(_)) => Box::new(anstream::stderr()),
            (Self::Stdout, Contents::Bytes(_)) => Box::new(io::stdout()),
            (Self::Stderr, Contents::Bytes(_)) => Box::new(io::stderr()),
        };
        stream
            .write_all(contents.as_ref())
            .and_then(|()| stream.flush())
            .map_err(Error::Terminal)
    }
}

/// `stdout` and `stderr` are available in every script and function unless shadowed by a local
/// variable. Writes are flushed immediately.
#[export_module]
pub mod functions {
    use crate::contents::Contents;

    /// `stdout` or `stderr`.
    pub type Stream = super::Stream;

    /// Writes CONTENTS (a string or blob) without a trailing newline.
    #[rhai_fn(global, pure, return_raw)]
    pub fn write(stream: &mut Stream, contents: Dynamic) -> Result<(), Box<EvalAltResult>> {
        Ok(stream.write(&Contents::try_from(contents)?)?)
    }

    /// Writes the text and a newline.
    #[rhai_fn(global, pure, return_raw)]
    pub fn writeln(stream: &mut Stream, text: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(stream.write(&Contents::Text(format!("{text}\n")))?)
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}

/// `stdout` and `stderr`, the constants every script and function has.
pub fn constants() -> Module {
    let mut constants = Module::new();
    constants
        .set_var("stdout", Stream::Stdout)
        .set_var("stderr", Stream::Stderr);
    constants
}
