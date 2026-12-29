//! Logging to stderr.

use std::io::Write;

use anstyle::AnsiColor;
use clap::ValueEnum;
// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

use crate::error::Error;
use crate::script::Started;

/// Log severity, ordered from lowest to highest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
pub enum LogLevel {
    Debug,
    #[default]
    Info,
    Warn,
    Error,
}

impl LogLevel {
    const fn name(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }

    const fn color(self) -> AnsiColor {
        match self {
            Self::Debug => AnsiColor::Blue,
            Self::Info => AnsiColor::Green,
            Self::Warn => AnsiColor::Yellow,
            Self::Error => AnsiColor::Red,
        }
    }

    fn log(self, context: &NativeCallContext, message: &str) -> Result<(), Error> {
        if self < Started::of(context).log_level {
            return Ok(());
        }
        let style = self.color().on_default();
        writeln!(
            anstream::stderr(),
            "{style}{}{style:#}: {message}",
            self.name()
        )
        .map_err(Error::Terminal)
    }
}

/// Logs lines to stderr as `LEVEL: message`, with colored levels on a terminal.
/// `rhaix run --log-level LEVEL` sets the minimum level (debug, info, warn, error; default: info).
#[export_module]
pub mod functions {
    use super::LogLevel;

    #[rhai_fn(return_raw)]
    pub fn debug(context: NativeCallContext, message: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(LogLevel::Debug.log(&context, message)?)
    }

    #[rhai_fn(return_raw)]
    pub fn info(context: NativeCallContext, message: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(LogLevel::Info.log(&context, message)?)
    }

    #[rhai_fn(return_raw)]
    pub fn warn(context: NativeCallContext, message: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(LogLevel::Warn.log(&context, message)?)
    }

    /// Logs at error level without exiting or throwing.
    #[rhai_fn(return_raw)]
    pub fn error(context: NativeCallContext, message: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(LogLevel::Error.log(&context, message)?)
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
