//! Regular expressions.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

#[derive(Clone)]
pub struct Regex(regex::Regex);

#[derive(Clone)]
pub struct Captures {
    groups: Vec<Group>,
}

#[derive(Clone)]
struct Group {
    name: Option<String>,
    /// Absent for a group that took no part in the match.
    text: Option<String>,
}

/// Rust's regular expressions: <https://docs.rs/regex/latest/regex/>
#[export_module]
pub mod functions {
    use rhai::Array;
    use rhai::INT;

    use super::Group;
    use crate::error::Error;

    /// A compiled regular expression.
    pub type Regex = super::Regex;
    /// What the groups of a regular expression matched.
    pub type Captures = super::Captures;

    #[rhai_fn(return_raw)]
    pub fn compile(pattern: &str) -> Result<Regex, Box<EvalAltResult>> {
        Ok(super::Regex(
            regex::Regex::new(pattern).map_err(Error::from)?,
        ))
    }

    #[rhai_fn(global, pure)]
    pub fn is_match(regex: &mut Regex, text: &str) -> bool {
        regex.0.is_match(text)
    }

    /// The first match, or ().
    #[rhai_fn(global, pure)]
    pub fn find(regex: &mut Regex, text: &str) -> Dynamic {
        regex
            .0
            .find(text)
            .map_or(Dynamic::UNIT, |found| found.as_str().into())
    }

    #[rhai_fn(global, pure)]
    pub fn find_all(regex: &mut Regex, text: &str) -> Array {
        regex
            .0
            .find_iter(text)
            .map(|found| found.as_str().into())
            .collect()
    }

    /// What the groups of the first match matched, or ().
    #[rhai_fn(global, pure)]
    pub fn captures(regex: &mut Regex, text: &str) -> Dynamic {
        regex.0.captures(text).map_or(Dynamic::UNIT, |captures| {
            Dynamic::from(Captures {
                groups: regex
                    .0
                    .capture_names()
                    .zip(captures.iter())
                    .map(|(name, group)| Group {
                        name: name.map(str::to_owned),
                        text: group.map(|group| group.as_str().to_owned()),
                    })
                    .collect(),
            })
        })
    }

    /// The text with each match replaced; $1 or $name in the replacement stands for a group.
    #[rhai_fn(global, pure)]
    pub fn replace_all(regex: &mut Regex, text: &str, replacement: &str) -> String {
        regex.0.replace_all(text, replacement).into_owned()
    }

    /// The parts of the text between the matches.
    #[rhai_fn(global, pure)]
    pub fn split(regex: &mut Regex, text: &str) -> Array {
        regex
            .0
            .split(text)
            .map(|part| part.to_owned().into())
            .collect()
    }

    /// What the group of that number matched, 0 for the whole match, or () for a group that took
    /// no part in the match.
    #[rhai_fn(global, pure, return_raw)]
    pub fn group(captures: &mut Captures, number: INT) -> Result<Dynamic, Box<EvalAltResult>> {
        let group = usize::try_from(number)
            .ok()
            .and_then(|index| captures.groups.get(index))
            .ok_or(Error::NoGroup(number))?;
        Ok(group.text.clone().map_or(Dynamic::UNIT, Dynamic::from))
    }

    /// What the group of that name matched, or () when it took no part in the match.
    #[rhai_fn(global, pure, return_raw)]
    pub fn named(captures: &mut Captures, name: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let group = captures
            .groups
            .iter()
            .find(|group| group.name.as_deref() == Some(name))
            .ok_or_else(|| Error::NoNamedGroup(name.to_owned()))?;
        Ok(group.text.clone().map_or(Dynamic::UNIT, Dynamic::from))
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
