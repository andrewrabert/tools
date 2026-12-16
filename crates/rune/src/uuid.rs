//! Universally unique identifiers.

use rune::{ContextError, Module};
use uuid::Uuid;

/// A version 4 UUID.
#[rune::function]
fn random() -> String {
    Uuid::new_v4().to_string()
}

/// Universally unique identifiers.
#[rune::module(::uuid)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(random)?;
    Ok(module)
}
