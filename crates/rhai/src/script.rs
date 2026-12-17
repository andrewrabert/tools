//! The script that was started.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

/// The script that was started.
#[export_module]
pub mod functions {
    use crate::error::Error;

    /// The file of the started script; throws for code from stdin or the command line.
    #[rhai_fn(return_raw)]
    pub fn path(context: NativeCallContext) -> Result<String, Box<EvalAltResult>> {
        context
            .tag()
            .and_then(|tag| tag.clone().into_string().ok())
            .ok_or_else(|| Error::NotStartedFromFile.into())
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
