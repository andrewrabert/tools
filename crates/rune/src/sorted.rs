//! Values as they are written to JSON, TOML and YAML.

use std::collections::BTreeMap;

use rune::runtime::{self, Object, OwnedTuple, Value};
use serde::ser::Error as _;
use serde::{Serialize, Serializer};

use crate::date;

/// A value whose objects have their keys in alphabetical order, as Rune itself gives them in a
/// different one each run.
pub struct Sorted {
    pub value: Value,
    pub dates: Dates,
}

/// What a date is written as.
#[derive(Clone, Copy)]
pub enum Dates {
    Text,
    Toml,
}

impl Serialize for Sorted {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let value = &self.value;
        let sorted = |value: &Value| Self {
            value: value.clone(),
            dates: self.dates,
        };
        if let Ok(object) = value.borrow_ref::<Object>() {
            let keys = object
                .iter()
                .map(|(key, value)| (key.as_str(), sorted(value)))
                .collect::<BTreeMap<_, _>>();
            serializer.collect_map(keys)
        } else if let Ok(items) = value.borrow_ref::<runtime::Vec>() {
            serializer.collect_seq(items.iter().map(sorted))
        } else if let Ok(items) = value.borrow_ref::<OwnedTuple>() {
            serializer.collect_seq(items.iter().map(sorted))
        } else if let Ok(option) = value.borrow_ref::<Option<Value>>() {
            Option::as_ref(&option).map(sorted).serialize(serializer)
        } else if let Some(text) = date::text(value) {
            match self.dates {
                Dates::Text => serializer.serialize_str(&text),
                Dates::Toml => text
                    .parse::<toml::value::Datetime>()
                    .map_err(S::Error::custom)?
                    .serialize(serializer),
            }
        } else {
            value.serialize(serializer)
        }
    }
}
