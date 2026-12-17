//! The arguments of a program, or of the script's own command line.

use rhai::Array;

use crate::error::Error;

/// Copied, so the script can go on using its strings.
pub struct Arguments(pub Vec<String>);

impl TryFrom<Array> for Arguments {
    type Error = Error;

    fn try_from(array: Array) -> Result<Self, Error> {
        array
            .into_iter()
            .map(|argument| argument.into_string().map_err(Error::NotAString))
            .collect::<Result<_, _>>()
            .map(Self)
    }
}
