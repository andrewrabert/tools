//! The arguments of a program, or of the script itself.

use rune::FromValue;
use rune::compile::meta::DocType;
use rune::runtime::{self, MaybeTypeOf, RuntimeError, Value};

/// Copied, so the script can go on using its strings.
pub struct Arguments(pub Vec<String>);

impl FromValue for Arguments {
    fn from_value(value: Value) -> Result<Self, RuntimeError> {
        value
            .borrow_ref::<runtime::Vec>()?
            .iter()
            .map(|argument| Ok(argument.borrow_string_ref()?.to_owned()))
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

impl MaybeTypeOf for Arguments {
    fn maybe_type_of() -> rune::alloc::Result<DocType> {
        runtime::Vec::maybe_type_of()
    }
}
