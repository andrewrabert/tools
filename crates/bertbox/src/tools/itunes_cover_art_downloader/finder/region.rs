use std::fmt;
use std::str::FromStr;

use anyhow::{Context, Error, Result};

/// The codes of the storefronts both finder pages offer.
const CODES: &[&str] = &[
    "ae", "ag", "ai", "am", "ao", "ar", "at", "au", "az", "bb", "bd", "be", "bg", "bh", "bm", "bn",
    "bo", "br", "bs", "bw", "by", "bz", "ca", "ch", "ci", "cl", "cn", "co", "cr", "cy", "cz", "de",
    "dk", "dm", "do", "dz", "ec", "ee", "eg", "es", "fi", "fr", "gb", "gd", "gh", "gr", "gt", "gy",
    "hk", "hn", "hr", "hu", "id", "ie", "il", "in", "is", "it", "jm", "jo", "jp", "ke", "kn", "kr",
    "kw", "ky", "kz", "lb", "lc", "li", "lk", "lt", "lu", "lv", "md", "mg", "mk", "ml", "mo", "ms",
    "mt", "mu", "mv", "mx", "my", "ne", "ng", "ni", "nl", "no", "np", "nz", "om", "pa", "pe", "ph",
    "pk", "pl", "pt", "py", "qa", "ro", "rs", "ru", "sa", "se", "sg", "si", "sk", "sn", "sr", "sv",
    "tc", "th", "tn", "tr", "tt", "tw", "tz", "ua", "ug", "us", "uy", "uz", "vc", "ve", "vg", "vn",
    "ye", "za",
];

/// A region Apple sells in, named by its two-letter code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Storefront(&'static str);

impl Storefront {
    /// Every storefront the finder pages offer.
    pub fn all() -> impl Iterator<Item = Self> {
        CODES.iter().copied().map(Self)
    }

    /// The two-letter code of the storefront, in lowercase.
    pub const fn code(self) -> &'static str {
        self.0
    }
}

impl FromStr for Storefront {
    type Err = Error;

    fn from_str(code: &str) -> Result<Self> {
        Self::all()
            .find(|storefront| storefront.0.eq_ignore_ascii_case(code))
            .with_context(|| format!("{code:?} is not a storefront of the artwork finder"))
    }
}

impl fmt::Display for Storefront {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// Where, and in which language, Apple TV titles are searched.
#[derive(Clone, Debug)]
pub struct Region {
    pub storefront: Storefront,
    /// The language of the artwork, such as `en-US`.
    pub locale: String,
}
