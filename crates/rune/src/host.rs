//! The machine the script runs on.

use std::env::consts;

use nix::unistd;
use rune::{ContextError, Module};

use crate::error::Error;

#[rune::function]
fn name() -> Result<String, Error> {
    unistd::gethostname()
        .map_err(|source| Error::Lookup {
            what: "the hostname".to_owned(),
            source: source.into(),
        })?
        .into_string()
        .map_err(|_| Error::HostnameEncoding)
}

#[rune::function]
const fn os() -> &'static str {
    consts::OS
}

#[rune::function]
const fn architecture() -> &'static str {
    consts::ARCH
}

/// The machine the script runs on.
#[rune::module(::host)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(name)?;
    module.function_meta(os)?;
    module.function_meta(architecture)?;
    Ok(module)
}
