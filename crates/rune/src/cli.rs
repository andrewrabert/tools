//! The command line of a script. The only module that talks to `clap`.

use std::collections::BTreeMap;
use std::io;
use std::process::ExitCode;

use clap::{Arg, ArgAction, ArgMatches};
use rune::alloc::fmt::TryWrite;
use rune::runtime::{Formatter, Protocol, VmResult};
use rune::{Any, ContextError, Module, vm_panic, vm_try, vm_write};

use crate::arguments::Arguments;

/// What `--help` is called, which every command has.
const HELP: &str = "help";

/// A command the script offers: the script itself, or one of its subcommands.
#[derive(Any)]
#[rune(item = ::cli)]
struct Command {
    name: String,
    about: String,
    arguments: Vec<Argument>,
    subcommands: Vec<Self>,
}

struct Argument {
    name: String,
    help: String,
    form: Form,
}

/// How an argument is written on the command line.
enum Form {
    /// `--name`
    Flag,
    /// `--name VALUE`
    Option { value: String },
    /// `--name VALUE`, any number of times
    Repeated { value: String },
    /// `NAME`
    Required,
    /// `[NAME]`
    Optional,
    /// `[NAME]...`, which takes whatever is left, options included
    Rest,
}

impl Command {
    #[rune::function(keep, path = Self::new)]
    fn new(name: &str, about: &str) -> Self {
        Self {
            name: name.to_owned(),
            about: about.to_owned(),
            arguments: Vec::new(),
            subcommands: Vec::new(),
        }
    }

    #[rune::function(keep)]
    fn flag(self, name: &str, help: &str) -> VmResult<Self> {
        self.declare(name, help, Form::Flag)
    }

    #[rune::function(keep)]
    fn option(self, name: &str, value: &str, help: &str) -> VmResult<Self> {
        let value = value.to_owned();
        self.declare(name, help, Form::Option { value })
    }

    #[rune::function(keep)]
    fn repeated(self, name: &str, value: &str, help: &str) -> VmResult<Self> {
        let value = value.to_owned();
        self.declare(name, help, Form::Repeated { value })
    }

    #[rune::function(keep)]
    fn required(self, name: &str, help: &str) -> VmResult<Self> {
        self.declare(name, help, Form::Required)
    }

    #[rune::function(keep)]
    fn optional(self, name: &str, help: &str) -> VmResult<Self> {
        self.declare(name, help, Form::Optional)
    }

    #[rune::function(keep)]
    fn rest(self, name: &str, help: &str) -> VmResult<Self> {
        self.declare(name, help, Form::Rest)
    }

    /// Adds an argument, or panics on one the command line could not tell from the others.
    fn declare(mut self, name: &str, help: &str, form: Form) -> VmResult<Self> {
        if name == HELP || name.is_empty() || name.starts_with('-') || name.contains(['=', ' ']) {
            vm_panic!(format!("{name:?} cannot name an argument"));
        }
        if self.argument_names().contains(&name) {
            vm_panic!(format!("argument {name:?} is declared twice"));
        }
        if let Form::Required | Form::Optional | Form::Rest = form {
            if !self.subcommands.is_empty() {
                vm_panic!(format!(
                    "{:?} has subcommands, so it cannot take {name:?}",
                    self.name
                ));
            }
            for earlier in &self.arguments {
                match (&earlier.form, &form) {
                    (Form::Rest, _) | (Form::Optional, Form::Required) => vm_panic!(format!(
                        "{name:?} cannot come after {:?}, which would take its value",
                        earlier.name
                    )),
                    _ => {}
                }
            }
        }
        self.arguments.push(Argument {
            name: name.to_owned(),
            help: help.to_owned(),
            form,
        });
        VmResult::Ok(self)
    }

    #[rune::function(keep)]
    fn subcommand(mut self, subcommand: Self) -> VmResult<Self> {
        let name = &subcommand.name;
        if name.is_empty() || name.starts_with('-') || name.contains(' ') {
            vm_panic!(format!("{name:?} cannot name a subcommand"));
        }
        if self.subcommands.iter().any(|other| other.name == *name) {
            vm_panic!(format!("subcommand {name:?} is declared twice"));
        }
        let inner = subcommand.argument_names();
        for argument in &self.arguments {
            if inner.contains(&argument.name.as_str()) {
                vm_panic!(format!("argument {:?} is declared twice", argument.name));
            }
            if let Form::Required | Form::Optional | Form::Rest = argument.form {
                vm_panic!(format!(
                    "{:?} takes {:?}, so it cannot have subcommands",
                    self.name, argument.name
                ));
            }
        }
        self.subcommands.push(subcommand);
        VmResult::Ok(self)
    }

    /// The names of the arguments of this command and of every command under it, which can be given
    /// together.
    fn argument_names(&self) -> Vec<&str> {
        self.arguments
            .iter()
            .map(|argument| argument.name.as_str())
            .chain(self.subcommands.iter().flat_map(Self::argument_names))
            .collect()
    }

    #[rune::function(keep)]
    fn parse(&self, Arguments(arguments): Arguments) -> Result<Given, Stopped> {
        let matches = self
            .parser()
            .bin_name(self.name.clone())
            .no_binary_name(true)
            .try_get_matches_from(arguments)
            .map_err(Stopped)?;
        let mut given = Given {
            subcommand: Vec::new(),
            values: BTreeMap::new(),
        };
        given.take(self, &matches);
        Ok(given)
    }

    fn parser(&self) -> clap::Command {
        let parser = clap::Command::new(self.name.clone())
            .about(self.about.clone())
            .disable_help_subcommand(true)
            .args(self.arguments.iter().map(Argument::parser));
        if self.subcommands.is_empty() {
            return parser;
        }
        parser
            .subcommand_required(true)
            .arg_required_else_help(true)
            .subcommands(self.subcommands.iter().map(Self::parser))
    }
}

impl Argument {
    fn parser(&self) -> Arg {
        let argument = Arg::new(self.name.clone()).help(self.help.clone());
        match &self.form {
            Form::Flag => argument.long(self.name.clone()).action(ArgAction::SetTrue),
            Form::Option { value } => argument.long(self.name.clone()).value_name(value.clone()),
            Form::Repeated { value } => argument
                .long(self.name.clone())
                .value_name(value.clone())
                .action(ArgAction::Append),
            Form::Required => argument.value_name(self.name.to_uppercase()).required(true),
            Form::Optional => argument.value_name(self.name.to_uppercase()),
            Form::Rest => argument
                .value_name(self.name.to_uppercase())
                .num_args(0..)
                .trailing_var_arg(true)
                .allow_hyphen_values(true),
        }
    }
}

/// What the command line gave the script.
#[derive(Any)]
#[rune(item = ::cli)]
struct Given {
    /// The subcommand, below the subcommand it belongs to.
    subcommand: Vec<String>,
    values: BTreeMap<String, Held>,
}

/// What was given for an argument.
enum Held {
    Flag(bool),
    One(Option<String>),
    Many(Vec<String>),
}

impl Given {
    /// Takes what `matches` has for `command` and the subcommand given.
    fn take(&mut self, command: &Command, matches: &ArgMatches) {
        for Argument { name, form, .. } in &command.arguments {
            let value = match form {
                Form::Flag => Held::Flag(matches.get_flag(name)),
                Form::Option { .. } | Form::Required | Form::Optional => {
                    Held::One(matches.get_one(name).cloned())
                }
                Form::Repeated { .. } | Form::Rest => Held::Many(
                    matches
                        .get_many(name)
                        .unwrap_or_default()
                        .cloned()
                        .collect(),
                ),
            };
            self.values.insert(name.clone(), value);
        }
        for subcommand in &command.subcommands {
            if let Some(matches) = matches.subcommand_matches(&subcommand.name) {
                self.subcommand.push(subcommand.name.clone());
                self.take(subcommand, matches);
            }
        }
    }

    #[rune::function(keep)]
    fn flag(&self, name: &str) -> VmResult<bool> {
        match self.values.get(name) {
            Some(Held::Flag(given)) => VmResult::Ok(*given),
            _ => vm_panic!(format!("no flag {name:?} is declared here")),
        }
    }

    #[rune::function(keep)]
    fn value(&self, name: &str) -> VmResult<Option<String>> {
        match self.values.get(name) {
            Some(Held::One(value)) => VmResult::Ok(value.clone()),
            _ => vm_panic!(format!(
                "no argument {name:?} with one value is declared here"
            )),
        }
    }

    #[rune::function(keep)]
    fn values(&self, name: &str) -> VmResult<Vec<String>> {
        match self.values.get(name) {
            Some(Held::Many(values)) => VmResult::Ok(values.clone()),
            _ => vm_panic!(format!(
                "no argument {name:?} with many values is declared here"
            )),
        }
    }
}

/// Why the script is not to go on: its help was asked for, or its arguments are wrong.
#[derive(Any, Debug, thiserror::Error)]
#[rune(item = ::cli)]
#[error(transparent)]
pub struct Stopped(clap::Error);

impl Stopped {
    /// Prints the help to stdout, or the mistake to stderr, giving the code to exit with.
    ///
    /// # Errors
    ///
    /// When it cannot be written.
    pub fn print(&self) -> io::Result<ExitCode> {
        self.0.print()?;
        Ok(if self.0.use_stderr() {
            ExitCode::from(2)
        } else {
            ExitCode::SUCCESS
        })
    }

    #[rune::function(keep, protocol = DISPLAY_FMT)]
    fn display(&self, formatter: &mut Formatter) -> VmResult<()> {
        vm_try!(vm_write!(formatter, "{self}"));
        VmResult::Ok(())
    }

    #[rune::function(keep, protocol = DEBUG_FMT)]
    fn debug(&self, formatter: &mut Formatter) -> VmResult<()> {
        self.display(formatter)
    }
}

/// The command line of the script.
#[rune::module(::cli)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.ty::<Command>()?;
    module.function_meta(Command::new__meta)?;
    module.function_meta(Command::flag__meta)?;
    module.function_meta(Command::option__meta)?;
    module.function_meta(Command::repeated__meta)?;
    module.function_meta(Command::required__meta)?;
    module.function_meta(Command::optional__meta)?;
    module.function_meta(Command::rest__meta)?;
    module.function_meta(Command::subcommand__meta)?;
    module.function_meta(Command::parse__meta)?;
    module.ty::<Given>()?;
    module.field_function(&Protocol::GET, "subcommand", |given: &Given| {
        if given.subcommand.is_empty() {
            vm_panic!("no subcommands are declared");
        }
        VmResult::Ok(given.subcommand.join(" "))
    })?;
    module.function_meta(Given::flag__meta)?;
    module.function_meta(Given::value__meta)?;
    module.function_meta(Given::values__meta)?;
    module.ty::<Stopped>()?;
    module.function_meta(Stopped::display__meta)?;
    module.function_meta(Stopped::debug__meta)?;
    Ok(module)
}
