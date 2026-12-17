//! The machine the script runs on.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

/// The machine the script runs on.
#[export_module]
pub mod functions {
    use std::env::consts;

    use nix::unistd;

    use crate::error::Error;

    /// The hostname.
    #[rhai_fn(return_raw)]
    pub fn name() -> Result<String, Box<EvalAltResult>> {
        Ok(unistd::gethostname()
            .map_err(|source| Error::Lookup {
                what: "the hostname".to_owned(),
                source: source.into(),
            })?
            .into_string()
            .map_err(|_| Error::HostnameEncoding)?)
    }

    /// Such as `linux` or `macos`.
    pub fn os() -> String {
        consts::OS.to_owned()
    }

    /// Such as `x86_64` or `aarch64`.
    pub fn architecture() -> String {
        consts::ARCH.to_owned()
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
