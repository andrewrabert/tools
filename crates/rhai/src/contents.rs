//! What a script writes, or gives to a program: text or a blob of bytes.

use rhai::{Blob, Dynamic};

use crate::error::Error;

#[derive(Clone)]
pub enum Contents {
    Text(String),
    Bytes(Blob),
}

impl AsRef<[u8]> for Contents {
    fn as_ref(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Bytes(bytes) => bytes,
        }
    }
}

impl TryFrom<Dynamic> for Contents {
    type Error = Error;

    fn try_from(value: Dynamic) -> Result<Self, Error> {
        if value.is_blob() {
            return Ok(Self::Bytes(value.cast()));
        }
        value
            .into_string()
            .map(Self::Text)
            .map_err(Error::NotContents)
    }
}
