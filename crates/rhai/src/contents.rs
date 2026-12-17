//! What a script writes, or gives to a program: text or a blob of bytes.

use rhai::Dynamic;

use crate::error::Error;

#[derive(Clone)]
pub struct Contents(pub Vec<u8>);

impl TryFrom<Dynamic> for Contents {
    type Error = Error;

    fn try_from(value: Dynamic) -> Result<Self, Error> {
        if value.is_blob() {
            return Ok(Self(value.cast()));
        }
        value
            .into_string()
            .map(|text| Self(text.into_bytes()))
            .map_err(Error::NotContents)
    }
}
