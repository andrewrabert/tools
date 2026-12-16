use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, Error, bail};
use clap::Args as ClapArgs;
use jiff::SignedDuration;
use monty_types::{MontyObject, is_identifier};
use serde_json::{Number, Value};

use crate::source::Source;

#[derive(ClapArgs)]
#[command(
    about = "Run Python in the Monty sandbox",
    after_help = "\
The program cannot reach files, environment variables, or the network; give it data with --define.
Monty runs a subset of Python: only part of the standard library and no third-party packages.

What the program prints goes to stdout, followed by the value of its last expression unless that is None.
An uncaught exception prints its traceback to stderr and exits 1.

Examples:
  monty -c '2 ** 100'
  monty -D name=world -D times:=3 -c 'f\"hello {name} \" * times'
  monty --timeout 5s script.py
  echo 'print(1 + 1)' | monty"
)]
pub struct Monty {
    /// Python file to run, or - for stdin [default: stdin, unless it is a terminal]
    #[arg(value_name = "FILE", conflicts_with = "code")]
    pub script: Option<Source>,
    /// Python code to run
    #[arg(short, long, value_name = "CODE")]
    pub code: Option<String>,
    /// Define a variable (repeatable): NAME=VALUE a string, NAME:=VALUE a JSON value
    #[arg(short = 'D', long = "define", value_name = "NAME=VALUE")]
    pub variables: Vec<Variable>,
    /// Stop the program with a `TimeoutError` after this long, such as 500ms or 1m30s
    #[arg(short, long, value_name = "DURATION")]
    pub timeout: Option<Timeout>,
}

#[derive(Clone)]
pub struct Variable {
    pub name: String,
    pub value: MontyObject,
}

impl FromStr for Variable {
    type Err = Error;

    fn from_str(definition: &str) -> Result<Self, Self::Err> {
        let (name, value) = definition
            .split_once('=')
            .context("expected NAME=VALUE or NAME:=VALUE")?;
        let (name, value) = match name.strip_suffix(':') {
            Some(name) => {
                let json = serde_json::from_str(value)
                    .with_context(|| format!("invalid value {value:?} (not JSON)"))?;
                (name, python_value(json)?)
            }
            None => (name, MontyObject::string(value)),
        };
        if !is_identifier(name) {
            bail!("{name:?} is not a Python variable name");
        }
        Ok(Self {
            name: name.to_owned(),
            value,
        })
    }
}

/// The Python value `json.loads` gives for `json`.
fn python_value(json: Value) -> Result<MontyObject, Error> {
    Ok(match json {
        Value::Null => MontyObject::none(),
        Value::Bool(value) => MontyObject::bool(value),
        Value::Number(number) => python_number(&number)?,
        Value::String(text) => MontyObject::string(text),
        Value::Array(items) => MontyObject::list(
            items
                .into_iter()
                .map(python_value)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Value::Object(entries) => MontyObject::dict(
            entries
                .into_iter()
                .map(|(key, value)| Ok((MontyObject::string(key), python_value(value)?)))
                .collect::<Result<Vec<_>, Error>>()?,
        ),
    })
}

fn python_number(number: &Number) -> Result<MontyObject, Error> {
    if let Some(integer) = number.as_i64() {
        return Ok(MontyObject::int(integer));
    }
    if number.is_u64() {
        bail!("{number} is too large; define it as a string and convert it with int()");
    }
    number
        .as_f64()
        .map(MontyObject::float)
        .with_context(|| format!("{number} is not a number Python can hold"))
}

#[derive(Clone, Copy)]
pub struct Timeout(pub Duration);

impl FromStr for Timeout {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let duration: SignedDuration = text.parse()?;
        Ok(Self(
            Duration::try_from(duration).context("a timeout cannot be negative")?,
        ))
    }
}
