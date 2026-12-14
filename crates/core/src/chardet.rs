use std::borrow::Cow;
use std::fmt;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::Encoding;

/// The encoding `data` is most likely in.
#[must_use]
pub fn guess(data: &[u8]) -> &'static Encoding {
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(data, true);
    detector.guess(None, Utf8Detection::Allow)
}

/// # Errors
/// Returns an error if `data` is malformed in the encoding it is most likely in.
pub fn to_utf8(data: &[u8]) -> Result<Cow<'_, str>, MalformedError> {
    let encoding = guess(data);
    let (text, _, malformed) = encoding.decode(data);
    if malformed {
        return Err(MalformedError {
            encoding: encoding.name(),
        });
    }
    Ok(text)
}

#[derive(Debug)]
pub struct MalformedError {
    pub encoding: &'static str,
}

impl fmt::Display for MalformedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not valid {}", self.encoding)
    }
}

impl std::error::Error for MalformedError {}
