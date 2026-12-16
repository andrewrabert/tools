//! YAML.

use rune::runtime::{Bytes, Value};
use rune::{ContextError, Module};

use crate::error::Error;
use crate::sorted::{Dates, Sorted};

#[rune::function]
fn from_string(text: &str) -> Result<Value, Error> {
    Ok(serde_saphyr::from_str(text)?)
}

#[rune::function]
fn from_bytes(bytes: &[u8]) -> Result<Value, Error> {
    Ok(serde_saphyr::from_slice(bytes)?)
}

#[rune::function]
fn to_string(value: Value) -> Result<String, Error> {
    write(value)
}

#[rune::function]
fn to_bytes(value: Value) -> Result<Bytes, Error> {
    Ok(Bytes::from_vec(write(value)?.into_bytes().try_into()?))
}

/// Never folds a long line.
fn write(value: Value) -> Result<String, Error> {
    let options = serde_saphyr::ser_options! {
        folded_wrap_chars: usize::MAX,
    };
    Ok(serde_saphyr::to_string_with_options(
        &Sorted {
            value,
            dates: Dates::Text,
        },
        options,
    )?)
}

/// YAML.
#[rune::module(::yaml)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(from_string)?;
    module.function_meta(from_bytes)?;
    module.function_meta(to_string)?;
    module.function_meta(to_bytes)?;
    Ok(module)
}
