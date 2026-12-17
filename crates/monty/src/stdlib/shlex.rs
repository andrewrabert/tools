//! Python's `shlex`, as far as it is about quoting.

use monty_types::{CallArgs, MontyObject};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Quote {
    s: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    split_command: Vec<String>,
}

pub fn quote(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Quote { s } = arguments::read(arguments)?;
    Ok(MontyObject::string(quoted(&s)))
}

pub fn join(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Join { split_command } = arguments::read(arguments)?;
    let words: Vec<_> = split_command.iter().map(|word| quoted(word)).collect();
    Ok(MontyObject::string(words.join(" ")))
}

/// The word, quoted as Python does if a shell would not read it as it is.
fn quoted(word: &str) -> String {
    let is_safe =
        |character: char| character.is_ascii_alphanumeric() || "_@%+=:,./-".contains(character);
    if !word.is_empty() && word.chars().all(is_safe) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\"'\"'"))
    }
}
