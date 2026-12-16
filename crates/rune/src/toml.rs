//! TOML.

use rune::alloc;
use rune::runtime::{Bytes, Object, Value};
use rune::{ContextError, Module};

use crate::date;
use crate::error::Error;
use crate::sorted::{Dates, Sorted};

#[rune::function]
fn from_string(text: &str) -> Result<Value, Error> {
    value(toml::Value::Table(toml::from_str(text)?))
}

#[rune::function]
fn from_bytes(bytes: &[u8]) -> Result<Value, Error> {
    value(toml::Value::Table(toml::from_slice(bytes)?))
}

#[rune::function]
fn to_string(value: Value) -> Result<String, Error> {
    Ok(toml::to_string(&Sorted {
        value,
        dates: Dates::Toml,
    })?)
}

#[rune::function]
fn to_bytes(value: Value) -> Result<Bytes, Error> {
    let text = toml::to_string(&Sorted {
        value,
        dates: Dates::Toml,
    })?;
    Ok(Bytes::from_vec(text.into_bytes().try_into()?))
}

fn value(toml: toml::Value) -> Result<Value, Error> {
    Ok(match toml {
        toml::Value::String(text) => Value::try_from(text.as_str())?,
        toml::Value::Integer(number) => Value::from(number),
        toml::Value::Float(number) => Value::from(number),
        toml::Value::Boolean(truth) => Value::from(truth),
        toml::Value::Datetime(datetime) => date::from_toml(&datetime)?,
        toml::Value::Array(items) => {
            let mut vector = alloc::Vec::new();
            for item in items {
                vector.try_push(value(item)?)?;
            }
            Value::vec(vector)?
        }
        toml::Value::Table(table) => {
            let mut object = Object::new();
            for (key, item) in table {
                object.insert(key.as_str().try_into()?, value(item)?)?;
            }
            Value::try_from(object)?
        }
    })
}

/// TOML.
#[rune::module(::toml)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(from_string)?;
    module.function_meta(from_bytes)?;
    module.function_meta(to_string)?;
    module.function_meta(to_bytes)?;
    Ok(module)
}
