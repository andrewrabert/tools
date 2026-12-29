//! The script that was started.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

use crate::log::LogLevel;

/// Per-engine script context stored in the Rhai engine tag.
#[derive(Clone)]
pub struct Started {
    pub file: Option<String>,
    pub log_level: LogLevel,
}

impl Started {
    pub fn of(context: &NativeCallContext) -> Self {
        context
            .tag()
            .and_then(|tag| tag.clone().try_cast())
            .expect("engine tag is always initialized with Started")
    }
}

/// The script that was started.
#[export_module]
pub mod functions {
    use super::Started;
    use crate::error::Error;

    /// The file of the started script; throws for code from stdin or the command line.
    #[rhai_fn(return_raw)]
    pub fn path(context: NativeCallContext) -> Result<String, Box<EvalAltResult>> {
        Started::of(&context)
            .file
            .ok_or_else(|| Error::NotStartedFromFile.into())
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
