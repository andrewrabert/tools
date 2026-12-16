//! What a script writes, hashes, or gives to a program: text or bytes.

use rune::FromValue;
use rune::compile::meta::DocType;
use rune::runtime::{Bytes, MaybeTypeOf, RuntimeError, Value};

pub struct Contents(pub Vec<u8>);

impl FromValue for Contents {
    fn from_value(value: Value) -> Result<Self, RuntimeError> {
        if let Ok(text) = value.borrow_string_ref() {
            return Ok(Self(text.as_bytes().to_vec()));
        }
        Ok(Self(value.borrow_ref::<Bytes>()?.to_vec()))
    }
}

impl MaybeTypeOf for Contents {
    fn maybe_type_of() -> rune::alloc::Result<DocType> {
        // Either of two types, which a signature cannot say.
        Value::maybe_type_of()
    }
}
