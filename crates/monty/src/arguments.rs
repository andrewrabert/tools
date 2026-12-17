//! What a script passes to a function, read into the type that the function takes.

use monty_types::unstable::{MontyNode, child, node};
use monty_types::{CallArgs, ObjectRef};
use serde::de::value::{Error as ReadError, MapDeserializer, SeqDeserializer};
use serde::de::{Error as _, IntoDeserializer, Visitor};
use serde::{Deserialize, Deserializer, forward_to_deserialize_any};

use crate::error::Error;

/// Reads a call's arguments into the fields of `T`.
pub fn read<'a, T: Deserialize<'a>>(arguments: &'a CallArgs) -> Result<T, Error> {
    T::deserialize(Call { arguments }).map_err(|error| Error::Arguments(error.to_string()))
}

/// Makes sure that a call has no arguments, for a function that takes none.
pub fn none(arguments: &CallArgs) -> Result<(), Error> {
    match arguments.args().len() + arguments.kwargs().len() {
        0 => Ok(()),
        given => Err(Error::Arguments(format!("takes no arguments, not {given}"))),
    }
}

struct Call<'a> {
    arguments: &'a CallArgs,
}

impl<'a> Deserializer<'a> for Call<'a> {
    type Error = ReadError;

    fn deserialize_struct<V: Visitor<'a>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, ReadError> {
        let positional: Vec<_> = self.arguments.args().collect();
        if positional.len() > fields.len() {
            return Err(ReadError::custom(format!(
                "takes {} arguments, not {}",
                fields.len(),
                positional.len()
            )));
        }
        let named = self
            .arguments
            .kwargs()
            .map(|(name, value)| {
                let name = name
                    .as_str()
                    .ok_or_else(|| ReadError::custom("an argument's name is not a string"))?;
                Ok((name, Argument(value)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        visitor.visit_map(MapDeserializer::new(
            fields
                .iter()
                .copied()
                .zip(positional.into_iter().map(Argument))
                .chain(named),
        ))
    }

    fn deserialize_any<V: Visitor<'a>>(self, _visitor: V) -> Result<V::Value, ReadError> {
        Err(ReadError::custom("arguments are read into a struct"))
    }

    forward_to_deserialize_any! {
        <V: Visitor<'a>>
        bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char str string bytes byte_buf option unit
        unit_struct newtype_struct seq tuple tuple_struct map enum identifier ignored_any
    }
}

struct Argument<'a>(ObjectRef<'a>);

impl<'a> IntoDeserializer<'a, ReadError> for Argument<'a> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

impl<'a> Deserializer<'a> for Argument<'a> {
    type Error = ReadError;

    fn deserialize_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, ReadError> {
        let Self(value) = self;
        match node(value) {
            MontyNode::None => visitor.visit_unit(),
            MontyNode::Bool(value) => visitor.visit_bool(*value),
            MontyNode::Int(value) => visitor.visit_i64(*value),
            MontyNode::Float(value) => visitor.visit_f64(*value),
            MontyNode::String(text) | MontyNode::Path(text) => visitor.visit_borrowed_str(text),
            MontyNode::Bytes(bytes) => visitor.visit_borrowed_bytes(bytes),
            MontyNode::List(items)
            | MontyNode::Tuple(items)
            | MontyNode::Set(items)
            | MontyNode::FrozenSet(items) => visitor.visit_seq(SeqDeserializer::new(
                items.iter().map(|&item| Self(child(value, item))),
            )),
            MontyNode::Dict(entries) => visitor.visit_map(MapDeserializer::new(
                entries
                    .iter()
                    .map(|&(key, item)| (Self(child(value, key)), Self(child(value, item)))),
            )),
            MontyNode::NamedTuple {
                field_names,
                values,
                ..
            } => visitor.visit_map(MapDeserializer::new(
                field_names
                    .iter()
                    .map(String::as_str)
                    .zip(values.iter().map(|&item| Self(child(value, item)))),
            )),
            _ => Err(ReadError::custom(format!(
                "cannot take a value of type {}",
                value.type_name()
            ))),
        }
    }

    fn deserialize_option<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, ReadError> {
        match node(self.0) {
            MontyNode::None => visitor.visit_none(),
            _ => visitor.visit_some(self),
        }
    }

    fn deserialize_newtype_struct<V: Visitor<'a>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, ReadError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'a>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, ReadError> {
        match self.0.as_str() {
            Some(variant) => visitor.visit_enum(variant.into_deserializer()),
            None => self.deserialize_any(visitor),
        }
    }

    /// Takes a value of any type, also those that cannot be read.
    fn deserialize_ignored_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, ReadError> {
        visitor.visit_unit()
    }

    forward_to_deserialize_any! {
        <V: Visitor<'a>>
        bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char str string bytes byte_buf unit
        unit_struct seq tuple tuple_struct map struct identifier
    }
}

/// What a script writes, or gives to a program: text or bytes.
pub struct Contents(pub Vec<u8>);

impl<'de> Deserialize<'de> for Contents {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TextOrBytes;

        impl Visitor<'_> for TextOrBytes {
            type Value = Contents;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a str or bytes")
            }

            fn visit_str<E>(self, text: &str) -> Result<Contents, E> {
                Ok(Contents(text.as_bytes().to_vec()))
            }

            fn visit_bytes<E>(self, bytes: &[u8]) -> Result<Contents, E> {
                Ok(Contents(bytes.to_vec()))
            }
        }

        deserializer.deserialize_any(TextOrBytes)
    }
}
