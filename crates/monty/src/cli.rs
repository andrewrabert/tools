//! The command line of a script.

use std::collections::HashSet;

use clap::ArgAction;
use monty_types::{CallArgs, MontyObject};
use serde::Deserialize;

use crate::arguments;
use crate::error::Error;
use crate::machine::Machine;

/// The exit code for a mistake in the arguments.
const MISTAKE: u8 = 2;

/// What `--help` is called, which every command has, and the fields that tell a subcommand.
const RESERVED: [&str; 3] = ["help", "command", "arguments"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    /// `--name`, which is there or not.
    Flag,
    /// `--name VALUE`
    Option,
    /// One argument by position.
    Value,
    /// All arguments that are left, whatever they look like.
    Rest,
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Option => "option",
            Self::Value => "value",
            Self::Rest => "rest",
        }
    }
}

/// Something a command takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Parameter {
    kind: Kind,
    name: String,
    help: Option<String>,
    short: Option<char>,
    /// What the help calls the value.
    metavar: Option<String>,
    repeated: bool,
    required: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Flag {
    name: String,
    help: Option<String>,
    short: Option<char>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Opt {
    name: String,
    help: Option<String>,
    short: Option<char>,
    metavar: Option<String>,
    repeated: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Value {
    name: String,
    help: Option<String>,
    required: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rest {
    name: String,
    help: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    name: String,
    about: String,
    parameters: Option<Vec<Parameter>>,
    commands: Option<Vec<Self>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Parse {
    command: Command,
    arguments: Option<Vec<String>>,
}

pub fn flag(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Flag { name, help, short } = arguments::read(arguments)?;
    Ok(Parameter {
        kind: Kind::Flag,
        name,
        help,
        short,
        metavar: None,
        repeated: false,
        required: false,
    }
    .into())
}

pub fn option(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Opt {
        name,
        help,
        short,
        metavar,
        repeated,
    } = arguments::read(arguments)?;
    Ok(Parameter {
        kind: Kind::Option,
        name,
        help,
        short,
        metavar,
        repeated: repeated == Some(true),
        required: false,
    }
    .into())
}

pub fn value(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Value {
        name,
        help,
        required,
    } = arguments::read(arguments)?;
    Ok(Parameter {
        kind: Kind::Value,
        name,
        help,
        short: None,
        metavar: None,
        repeated: false,
        required: required != Some(false),
    }
    .into())
}

pub fn rest(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Rest { name, help } = arguments::read(arguments)?;
    Ok(Parameter {
        kind: Kind::Rest,
        name,
        help,
        short: None,
        metavar: None,
        repeated: true,
        required: false,
    }
    .into())
}

pub fn command(_: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Command {
        name,
        about,
        parameters,
        commands,
    } = arguments::read(arguments)?;
    Ok(Command {
        name,
        about,
        parameters,
        commands,
    }
    .into())
}

/// Reads the arguments, or ends the script after printing its help or the mistake.
pub fn parse(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Parse { command, arguments } = arguments::read(arguments)?;
    command.check()?;
    let arguments = arguments.unwrap_or_else(|| machine.arguments.clone());
    let matches = command
        .clap()
        .no_binary_name(true)
        .try_get_matches_from(arguments)
        .map_err(|stopped| {
            // Nowhere is left to tell that the help could not be printed.
            let _ = stopped.print();
            Error::CommandLineStopped(if stopped.use_stderr() { MISTAKE } else { 0 })
        })?;
    Ok(command.parsed(&matches))
}

impl Command {
    /// Finds what `clap` would only notice in a debug build.
    fn check(&self) -> Result<(), Error> {
        let mistake = |mistake: String| Err(Error::Declaration(mistake));
        let mut names = HashSet::from(RESERVED);
        let mut shorts = HashSet::from(['h']);
        let mut by_position: Option<&Parameter> = None;
        for parameter in self.parameters() {
            let name = &parameter.name;
            if !name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
                || !name.starts_with(|first: char| first.is_ascii_alphabetic())
            {
                return mistake(format!(
                    "{name:?} is not a parameter's name, such as dry_run"
                ));
            }
            if !names.insert(name) {
                return mistake(format!("the name {name:?} is taken"));
            }
            if let Some(short) = parameter.short
                && (!short.is_ascii_alphanumeric() || !shorts.insert(short))
            {
                return mistake(format!("{name:?} cannot be -{short}"));
            }
            if matches!(parameter.kind, Kind::Value | Kind::Rest) {
                if let Some(earlier) = by_position
                    && (earlier.kind == Kind::Rest || parameter.required && !earlier.required)
                {
                    return mistake(format!(
                        "{name:?} cannot come after {:?}, which would take its value",
                        earlier.name
                    ));
                }
                by_position = Some(parameter);
            }
        }
        let mut commands = HashSet::new();
        for command in self.commands() {
            if !commands.insert(&command.name) {
                return mistake(format!("command {:?} is declared twice", command.name));
            }
            command.check()?;
        }
        Ok(())
    }

    fn parameters(&self) -> &[Parameter] {
        self.parameters.as_deref().unwrap_or_default()
    }

    fn commands(&self) -> &[Self] {
        self.commands.as_deref().unwrap_or_default()
    }

    fn clap(&self) -> clap::Command {
        clap::Command::new(self.name.clone())
            .bin_name(self.name.clone())
            .about(self.about.clone())
            .args(self.parameters().iter().map(Parameter::clap))
            .subcommands(self.commands().iter().map(Self::clap))
            .subcommand_required(!self.commands().is_empty())
            .arg_required_else_help(!self.commands().is_empty())
            .disable_help_subcommand(true)
    }

    /// What was given for each parameter, by its name, then the subcommand and its arguments.
    fn parsed(&self, matches: &clap::ArgMatches) -> MontyObject {
        let mut names = Vec::new();
        let mut values = Vec::new();
        for parameter in self.parameters() {
            names.push(parameter.name.clone());
            values.push(parameter.parsed(matches));
        }
        if let Some((name, matches)) = matches.subcommand()
            && let Some(command) = self.commands().iter().find(|command| command.name == name)
        {
            names.extend(["command".to_owned(), "arguments".to_owned()]);
            values.extend([MontyObject::string(name), command.parsed(matches)]);
        }
        MontyObject::named_tuple("Arguments", names, values)
    }
}

impl From<Command> for MontyObject {
    fn from(command: Command) -> Self {
        let parameters = command.parameters.unwrap_or_default();
        let commands = command.commands.unwrap_or_default();
        Self::named_tuple(
            "Command",
            ["name", "about", "parameters", "commands"],
            [
                Self::string(command.name),
                Self::string(command.about),
                Self::list(parameters.into_iter().map(Self::from)),
                Self::list(commands.into_iter().map(Self::from)),
            ],
        )
    }
}

impl Parameter {
    fn clap(&self) -> clap::Arg {
        let long = self.name.replace('_', "-");
        let arg = clap::Arg::new(self.name.clone()).required(self.required);
        let arg = match self.kind {
            Kind::Flag => arg.long(long).action(ArgAction::SetTrue),
            Kind::Option if self.repeated => arg.long(long).action(ArgAction::Append),
            Kind::Option => arg.long(long),
            Kind::Value => arg.value_name(self.name.to_uppercase()),
            Kind::Rest => arg
                .value_name(self.name.to_uppercase())
                .num_args(0..)
                .trailing_var_arg(true)
                .allow_hyphen_values(true),
        };
        let arg = match &self.metavar {
            Some(metavar) => arg.value_name(metavar.clone()),
            None => arg,
        };
        let arg = match self.short {
            Some(short) => arg.short(short),
            None => arg,
        };
        match &self.help {
            Some(help) => arg.help(help.clone()),
            None => arg,
        }
    }

    fn parsed(&self, matches: &clap::ArgMatches) -> MontyObject {
        match self.kind {
            Kind::Flag => MontyObject::bool(matches.get_flag(&self.name)),
            Kind::Option | Kind::Value | Kind::Rest if self.repeated => MontyObject::list(
                matches
                    .get_many::<String>(&self.name)
                    .unwrap_or_default()
                    .map(MontyObject::string),
            ),
            Kind::Option | Kind::Value | Kind::Rest => matches
                .get_one::<String>(&self.name)
                .map_or_else(MontyObject::none, MontyObject::string),
        }
    }
}

impl From<Parameter> for MontyObject {
    fn from(parameter: Parameter) -> Self {
        let text = |text: Option<String>| text.map_or_else(Self::none, Self::string);
        Self::named_tuple(
            "Parameter",
            [
                "kind", "name", "help", "short", "metavar", "repeated", "required",
            ],
            [
                Self::string(parameter.kind.name()),
                Self::string(parameter.name),
                text(parameter.help),
                text(parameter.short.map(String::from)),
                text(parameter.metavar),
                Self::bool(parameter.repeated),
                Self::bool(parameter.required),
            ],
        )
    }
}
