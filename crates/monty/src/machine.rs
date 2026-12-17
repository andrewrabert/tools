//! The machine, as one script sees it.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};

/// What a script can change without it reaching beyond the script and the programs it runs.
pub struct Machine {
    /// What was on the command line after the script.
    pub arguments: Vec<String>,
    /// What runs the script again, if it is a file.
    pub rerun: Option<Vec<String>>,
    pub environment: Environment,
}

/// The environment variables of the script, which the programs it runs inherit.
#[derive(Clone)]
pub struct Environment(pub BTreeMap<OsString, OsString>);

impl Environment {
    pub fn inherited() -> Self {
        Self(std::env::vars_os().collect())
    }

    pub fn get(&self, name: &str) -> Option<&OsStr> {
        self.0.get(OsStr::new(name)).map(OsString::as_os_str)
    }
}
