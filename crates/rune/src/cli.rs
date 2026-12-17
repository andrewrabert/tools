//! The command line of a script: the part of `clap` that scripts use, under clap's own names.

use std::io;
use std::process::ExitCode;

use clap::builder::ValueRange;
use rune::alloc::fmt::TryWrite;
use rune::runtime::{
    Formatter, Range, RangeFrom, RangeFull, RangeInclusive, RangeTo, RangeToInclusive,
    RuntimeError, Value, VmResult,
};
use rune::{Any, ContextError, FromValue, Module, vm_panic, vm_try, vm_write};

use crate::arguments::Arguments;

/// What `--help` and `-h` are called, which every command has.
const HELP: &str = "help";
const HELP_SHORT: char = 'h';

#[derive(Any, Debug, Clone, Copy)]
#[rune(item = ::cli)]
enum ArgAction {
    #[rune(constructor)]
    SetTrue,
    #[rune(constructor)]
    Append,
}

impl From<ArgAction> for clap::ArgAction {
    fn from(action: ArgAction) -> Self {
        match action {
            ArgAction::SetTrue => Self::SetTrue,
            ArgAction::Append => Self::Append,
        }
    }
}

/// How many values an argument takes: a number or a range of them.
struct NumArgs(ValueRange);

impl FromValue for NumArgs {
    fn from_value(value: Value) -> Result<Self, RuntimeError> {
        let range = if let Ok(range) = value.borrow_ref::<Range>() {
            (range.start.as_usize()?..range.end.as_usize()?).into()
        } else if let Ok(range) = value.borrow_ref::<RangeFrom>() {
            (range.start.as_usize()?..).into()
        } else if let Ok(range) = value.borrow_ref::<RangeInclusive>() {
            (range.start.as_usize()?..=range.end.as_usize()?).into()
        } else if let Ok(range) = value.borrow_ref::<RangeTo>() {
            (..range.end.as_usize()?).into()
        } else if let Ok(range) = value.borrow_ref::<RangeToInclusive>() {
            (..=range.end.as_usize()?).into()
        } else if value.borrow_ref::<RangeFull>().is_ok() {
            (..).into()
        } else {
            value.as_usize()?.into()
        };
        Ok(Self(range))
    }
}

impl rune::runtime::MaybeTypeOf for NumArgs {
    fn maybe_type_of() -> rune::alloc::Result<rune::compile::meta::DocType> {
        // Any of several types, which a signature cannot say.
        Value::maybe_type_of()
    }
}

#[derive(Any)]
#[rune(item = ::cli)]
struct Arg(clap::Arg);

impl Arg {
    #[rune::function(keep, path = Self::new)]
    fn new(id: &str) -> Self {
        Self(clap::Arg::new(id.to_owned()))
    }

    #[rune::function(keep)]
    fn long(self, long: &str) -> Self {
        Self(self.0.long(long.to_owned()))
    }

    #[rune::function(keep)]
    fn short(self, short: char) -> Self {
        Self(self.0.short(short))
    }

    #[rune::function(keep)]
    fn help(self, help: &str) -> Self {
        Self(self.0.help(help.to_owned()))
    }

    #[rune::function(keep)]
    fn value_name(self, name: &str) -> Self {
        Self(self.0.value_name(name.to_owned()))
    }

    #[rune::function(keep)]
    fn required(self, required: bool) -> Self {
        Self(self.0.required(required))
    }

    #[rune::function(keep)]
    fn action(self, action: ArgAction) -> Self {
        Self(self.0.action(clap::ArgAction::from(action)))
    }

    #[rune::function(keep)]
    fn num_args(self, NumArgs(range): NumArgs) -> Self {
        Self(self.0.num_args(range))
    }

    #[rune::function(keep)]
    fn trailing_var_arg(self, trailing: bool) -> Self {
        Self(self.0.trailing_var_arg(trailing))
    }

    #[rune::function(keep)]
    fn allow_hyphen_values(self, allow: bool) -> Self {
        Self(self.0.allow_hyphen_values(allow))
    }
}

#[derive(Any)]
#[rune(item = ::cli)]
struct Command(clap::Command);

impl Command {
    #[rune::function(keep, path = Self::new)]
    fn new(name: &str) -> Self {
        Self(clap::Command::new(name.to_owned()))
    }

    #[rune::function(keep)]
    fn about(self, about: &str) -> Self {
        Self(self.0.about(about.to_owned()))
    }

    #[rune::function(keep)]
    fn arg(self, Arg(arg): Arg) -> Self {
        Self(self.0.arg(arg))
    }

    #[rune::function(keep)]
    fn subcommand(self, Self(subcommand): Self) -> Self {
        Self(self.0.subcommand(subcommand))
    }

    #[rune::function(keep)]
    fn subcommand_required(self, required: bool) -> Self {
        Self(self.0.subcommand_required(required))
    }

    #[rune::function(keep)]
    fn arg_required_else_help(self, help: bool) -> Self {
        Self(self.0.arg_required_else_help(help))
    }

    #[rune::function(keep)]
    fn try_get_matches_from(
        &self,
        Arguments(arguments): Arguments,
    ) -> VmResult<Result<ArgMatches, Stopped>> {
        if let Err(mistake) = declared_soundly(&self.0) {
            vm_panic!(mistake);
        }
        VmResult::Ok(
            self.0
                .clone()
                .bin_name(self.0.get_name().to_owned())
                .no_binary_name(true)
                .try_get_matches_from(arguments)
                .map(|matches| ArgMatches {
                    command: self.0.clone(),
                    matches,
                })
                .map_err(Stopped),
        )
    }
}

/// Finds what `clap` would only notice in a debug build.
fn declared_soundly(command: &clap::Command) -> Result<(), String> {
    let args: Vec<_> = command.get_arguments().collect();
    for (index, arg) in args.iter().enumerate() {
        let id = arg.get_id();
        let long = arg.get_long();
        let short = arg.get_short();
        if id == HELP || long == Some(HELP) || short == Some(HELP_SHORT) {
            return Err(format!("argument {id:?} is in the way of --help"));
        }
        if long.is_some_and(|long| long.is_empty() || long.starts_with('-') || long.contains('='))
            || short.is_some_and(|short| matches!(short, '-' | '=') || short.is_whitespace())
        {
            return Err(format!("argument {id:?} cannot be written like that"));
        }
        if args[..index].iter().any(|earlier| {
            earlier.get_id() == id
                || long.is_some() && earlier.get_long() == long
                || short.is_some() && earlier.get_short() == short
        }) {
            return Err(format!("argument {id:?} is declared twice"));
        }
        let takes_no_value = matches!(arg.get_action(), clap::ArgAction::SetTrue)
            || arg.get_num_args() == Some(ValueRange::EMPTY);
        if takes_no_value
            && (arg.is_positional()
                || arg.is_allow_hyphen_values_set()
                || arg
                    .get_num_args()
                    .is_some_and(|range| range != ValueRange::EMPTY))
        {
            return Err(format!("argument {id:?} takes no value"));
        }
        if arg.is_trailing_var_arg_set() && !(arg.is_positional() && takes_several(arg)) {
            return Err(format!(
                "argument {id:?} cannot be trailing_var_arg without taking several values by position"
            ));
        }
    }

    let positionals: Vec<_> = command.get_positionals().collect();
    for pair in positionals.windows(2) {
        let [earlier, later] = [pair[0], pair[1]];
        let is_last_pair = later.get_id() == positionals[positionals.len() - 1].get_id();
        if later.is_required_set() && !earlier.is_required_set()
            || earlier.is_trailing_var_arg_set()
            || takes_several(earlier)
                && !(is_last_pair && later.is_required_set() && !takes_several(later))
        {
            return Err(format!(
                "argument {:?} cannot come after {:?}, which would take its value",
                later.get_id(),
                earlier.get_id()
            ));
        }
    }

    let subcommands: Vec<_> = command.get_subcommands().collect();
    for (index, subcommand) in subcommands.iter().enumerate() {
        let name = subcommand.get_name();
        if subcommands[..index]
            .iter()
            .any(|earlier| earlier.get_name() == name)
        {
            return Err(format!("subcommand {name:?} is declared twice"));
        }
        declared_soundly(subcommand)?;
    }
    Ok(())
}

fn takes_several(arg: &clap::Arg) -> bool {
    matches!(arg.get_action(), clap::ArgAction::Append)
        || arg
            .get_num_args()
            .is_some_and(|range| range.max_values() > 1)
}

#[derive(Any)]
#[rune(item = ::cli)]
struct ArgMatches {
    /// What was declared, as `clap` only tells an unknown argument from one not given in a debug
    /// build.
    command: clap::Command,
    matches: clap::ArgMatches,
}

impl ArgMatches {
    #[rune::function(keep)]
    fn get_flag(&self, id: &str) -> VmResult<bool> {
        vm_try!(self.declares(id));
        match self.matches.try_get_one::<bool>(id) {
            Ok(Some(flag)) => VmResult::Ok(*flag),
            Ok(None) | Err(_) => vm_panic!(format!("argument {id:?} is not a flag")),
        }
    }

    #[rune::function(keep)]
    fn get_one(&self, id: &str) -> VmResult<Option<String>> {
        vm_try!(self.declares(id));
        match self.matches.try_get_one::<String>(id) {
            Ok(value) => VmResult::Ok(value.cloned()),
            Err(_) => vm_panic!(format!("argument {id:?} is a flag")),
        }
    }

    #[rune::function(keep)]
    fn get_many(&self, id: &str) -> VmResult<Option<Vec<String>>> {
        vm_try!(self.declares(id));
        match self.matches.try_get_many::<String>(id) {
            Ok(values) => VmResult::Ok(values.map(|values| values.cloned().collect())),
            Err(_) => vm_panic!(format!("argument {id:?} is a flag")),
        }
    }

    #[rune::function(keep)]
    fn subcommand(&self) -> Option<(String, Self)> {
        let (name, matches) = self.matches.subcommand()?;
        let command = self.command.find_subcommand(name)?.clone();
        Some((
            name.to_owned(),
            Self {
                command,
                matches: matches.clone(),
            },
        ))
    }

    fn declares(&self, id: &str) -> VmResult<()> {
        if !self.command.get_arguments().any(|arg| arg.get_id() == id) {
            vm_panic!(format!("no argument {id:?} is declared here"));
        }
        VmResult::Ok(())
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
    module.ty::<ArgAction>()?;
    module.ty::<Arg>()?;
    module.function_meta(Arg::new__meta)?;
    module.function_meta(Arg::long__meta)?;
    module.function_meta(Arg::short__meta)?;
    module.function_meta(Arg::help__meta)?;
    module.function_meta(Arg::value_name__meta)?;
    module.function_meta(Arg::required__meta)?;
    module.function_meta(Arg::action__meta)?;
    module.function_meta(Arg::num_args__meta)?;
    module.function_meta(Arg::trailing_var_arg__meta)?;
    module.function_meta(Arg::allow_hyphen_values__meta)?;
    module.ty::<Command>()?;
    module.function_meta(Command::new__meta)?;
    module.function_meta(Command::about__meta)?;
    module.function_meta(Command::arg__meta)?;
    module.function_meta(Command::subcommand__meta)?;
    module.function_meta(Command::subcommand_required__meta)?;
    module.function_meta(Command::arg_required_else_help__meta)?;
    module.function_meta(Command::try_get_matches_from__meta)?;
    module.ty::<ArgMatches>()?;
    module.function_meta(ArgMatches::get_flag__meta)?;
    module.function_meta(ArgMatches::get_one__meta)?;
    module.function_meta(ArgMatches::get_many__meta)?;
    module.function_meta(ArgMatches::subcommand__meta)?;
    module.ty::<Stopped>()?;
    module.function_meta(Stopped::display__meta)?;
    module.function_meta(Stopped::debug__meta)?;
    Ok(module)
}
