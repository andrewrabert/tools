//! JSON.

use rune::runtime::{Bytes, Value};
use rune::{ContextError, Module};

use crate::error::Error;
use crate::sorted::{Dates, Sorted};

#[rune::function]
fn from_string(text: &str) -> Result<Value, Error> {
    serde_json::from_str(text).map_err(Error::JsonRead)
}

#[rune::function]
fn from_bytes(bytes: &[u8]) -> Result<Value, Error> {
    serde_json::from_slice(bytes).map_err(Error::JsonRead)
}

#[rune::function]
fn to_string(value: Value) -> Result<String, Error> {
    serde_json::to_string(&Sorted {
        value,
        dates: Dates::Text,
    })
    .map_err(Error::JsonWrite)
}

#[rune::function]
fn to_string_pretty(value: Value) -> Result<String, Error> {
    serde_json::to_string_pretty(&Sorted {
        value,
        dates: Dates::Text,
    })
    .map_err(Error::JsonWrite)
}

#[rune::function]
fn to_bytes(value: Value) -> Result<Bytes, Error> {
    let text = serde_json::to_string(&Sorted {
        value,
        dates: Dates::Text,
    })
    .map_err(Error::JsonWrite)?;
    Ok(Bytes::from_vec(text.into_bytes().try_into()?))
}

/// JSON.
#[rune::module(::json)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(from_string)?;
    module.function_meta(from_bytes)?;
    module.function_meta(to_string)?;
    module.function_meta(to_string_pretty)?;
    module.function_meta(to_bytes)?;
    Ok(module)
}
