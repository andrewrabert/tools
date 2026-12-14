use std::fmt;
use std::str::FromStr;

#[derive(Debug)]
pub enum Error {
    Empty,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("password cannot be empty"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone)]
pub struct Password(String);

impl Password {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Password {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.is_empty() {
            return Err(Error::Empty);
        }
        Ok(Self(text.to_owned()))
    }
}
