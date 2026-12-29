//! The command line of a script: the part of `clap` that scripts use, under clap's own names.

use std::fmt;
use std::io;
use std::process::ExitCode;
use std::sync::Arc;

use clap::builder::ValueRange;
use rhai::INT;
// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

use crate::error::Error;

/// What `--help` and `-h` are called, which every command has.
const HELP: &str = "help";
const HELP_SHORT: char = 'h';

#[derive(Debug, Clone, Copy)]
pub enum ArgAction {
    SetTrue,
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

#[derive(Clone)]
pub struct Arg(clap::Arg);

#[derive(Clone)]
pub struct Command(clap::Command);

impl Command {
    /// # Errors
    ///
    /// Returns an error when the command's argument declarations conflict.
    pub fn into_clap(self) -> Result<clap::Command, Error> {
        declared_soundly(&self.0).map_err(Error::Declaration)?;
        Ok(self.0)
    }
}

#[derive(Clone)]
pub struct ArgMatches {
    /// What was declared, as `clap` only tells an unknown argument from one not given in a debug
    /// build.
    command: clap::Command,
    matches: clap::ArgMatches,
}

impl ArgMatches {
    fn declares(&self, id: &str) -> Result<(), Error> {
        if !self.command.get_arguments().any(|arg| arg.get_id() == id) {
            return Err(Error::Declaration(format!(
                "no argument {id:?} is declared here"
            )));
        }
        Ok(())
    }
}

/// Why the script is not to go on: its help was asked for, or its arguments are wrong.
#[derive(Debug, Clone)]
pub struct Stopped(Arc<clap::Error>);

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
}

impl fmt::Display for Stopped {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for Stopped {}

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

/// A number of values a script gives, which cannot be negative.
fn count(number: INT) -> Result<usize, Error> {
    usize::try_from(number).map_err(|_| Error::ValueCount(number))
}

/// The command line of a script, as clap takes it: <https://docs.rs/clap/latest/clap/>
///
/// For shell completions, define `fn command()` returning a `cli::Command` and use
/// `command().try_get_matches_from(args)` in `main(args)`. The shell then asks the script itself
/// what could come next, each time, which runs initialization and `command()`, including their
/// imports, but not `main()`: keep operational work in `main()`. See `rhaix completions --help`
/// for shell setup.
#[export_module]
pub mod functions {
    use rhai::INT;
    use std::ops::{Range, RangeInclusive};
    use std::sync::Arc;

    use rhai::Array;

    use clap_complete::engine::{ArgValueCandidates, CompletionCandidate};
    use rhai::FnPtr;

    use super::{count, declared_soundly};
    use crate::arguments::Arguments;
    use crate::error::Error;
    use crate::script::{Purpose, Started};

    /// What an argument does with what it is given: `SET_TRUE` makes it a flag, true when given;
    /// `APPEND` gathers each value it is given.
    pub type ArgAction = super::ArgAction;
    /// An argument a command takes.
    pub type Arg = super::Arg;
    /// What a script, or a subcommand of it, takes.
    pub type Command = super::Command;
    /// The arguments as a command took them.
    pub type ArgMatches = super::ArgMatches;
    /// Why the script is not to go on: its help was asked for, or its arguments are wrong; rhaix
    /// prints it and exits when the script does not catch it.
    pub type Stopped = super::Stopped;

    pub const SET_TRUE: ArgAction = ArgAction::SetTrue;
    pub const APPEND: ArgAction = ArgAction::Append;

    /// An argument that is positional until it is given a long or a short name.
    #[rhai_fn(name = "arg")]
    pub fn new_arg(id: &str) -> Arg {
        super::Arg(clap::Arg::new(id.to_owned()))
    }

    pub fn command(name: &str) -> Command {
        super::Command(clap::Command::new(name.to_owned()))
    }

    #[rhai_fn(global, pure)]
    pub fn long(arg: &mut Arg, long: &str) -> Arg {
        super::Arg(arg.0.clone().long(long.to_owned()))
    }

    #[rhai_fn(global, pure)]
    pub fn short(arg: &mut Arg, short: char) -> Arg {
        super::Arg(arg.0.clone().short(short))
    }

    #[rhai_fn(global, pure)]
    pub fn help(arg: &mut Arg, help: &str) -> Arg {
        super::Arg(arg.0.clone().help(help.to_owned()))
    }

    #[rhai_fn(global, pure)]
    pub fn value_name(arg: &mut Arg, name: &str) -> Arg {
        super::Arg(arg.0.clone().value_name(name.to_owned()))
    }

    #[rhai_fn(global, pure)]
    pub fn required(arg: &mut Arg, required: bool) -> Arg {
        super::Arg(arg.0.clone().required(required))
    }

    #[rhai_fn(global, pure)]
    pub fn action(arg: &mut Arg, action: ArgAction) -> Arg {
        super::Arg(arg.0.clone().action(clap::ArgAction::from(action)))
    }

    /// Completes the value in a shell with the strings the closure returns; any other value is
    /// still taken. The closure is called only when a shell asks what could come next, and then
    /// each time, whichever argument is being completed: keep it quick.
    #[rhai_fn(global, pure, return_raw)]
    pub fn value_candidates(
        context: NativeCallContext,
        arg: &mut Arg,
        candidates: FnPtr,
    ) -> Result<Arg, Box<EvalAltResult>> {
        match Started::of(&context).purpose {
            Purpose::Running => Ok(arg.clone()),
            Purpose::Completing => {
                let candidates = candidates
                    .call_within_context::<Array>(&context, ())?
                    .into_iter()
                    .map(|candidate| candidate.into_string().map_err(Error::NotAString))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(super::Arg(arg.0.clone().add(ArgValueCandidates::new(
                    move || candidates.iter().map(CompletionCandidate::new).collect(),
                ))))
            }
        }
    }

    /// Exactly that many values.
    #[rhai_fn(global, pure, name = "num_args", return_raw)]
    pub fn num_args_exactly(arg: &mut Arg, number: INT) -> Result<Arg, Box<EvalAltResult>> {
        Ok(super::Arg(arg.0.clone().num_args(count(number)?)))
    }

    #[rhai_fn(global, pure, name = "num_args", return_raw)]
    pub fn num_args_range(arg: &mut Arg, range: Range<INT>) -> Result<Arg, Box<EvalAltResult>> {
        Ok(super::Arg(
            arg.0
                .clone()
                .num_args(count(range.start)?..count(range.end)?),
        ))
    }

    #[rhai_fn(global, pure, name = "num_args", return_raw)]
    pub fn num_args_range_inclusive(
        arg: &mut Arg,
        range: RangeInclusive<INT>,
    ) -> Result<Arg, Box<EvalAltResult>> {
        Ok(super::Arg(
            arg.0
                .clone()
                .num_args(count(*range.start())?..=count(*range.end())?),
        ))
    }

    /// At least that many values, as Rhai has no range without an end.
    #[rhai_fn(global, pure, return_raw)]
    pub fn num_args_min(arg: &mut Arg, number: INT) -> Result<Arg, Box<EvalAltResult>> {
        Ok(super::Arg(arg.0.clone().num_args(count(number)?..)))
    }

    #[rhai_fn(global, pure)]
    pub fn trailing_var_arg(arg: &mut Arg, trailing: bool) -> Arg {
        super::Arg(arg.0.clone().trailing_var_arg(trailing))
    }

    #[rhai_fn(global, pure)]
    pub fn allow_hyphen_values(arg: &mut Arg, allow: bool) -> Arg {
        super::Arg(arg.0.clone().allow_hyphen_values(allow))
    }

    #[rhai_fn(global, pure)]
    pub fn about(command: &mut Command, about: &str) -> Command {
        super::Command(command.0.clone().about(about.to_owned()))
    }

    #[rhai_fn(global, pure, name = "arg")]
    pub fn command_arg(command: &mut Command, arg: Arg) -> Command {
        super::Command(command.0.clone().arg(arg.0))
    }

    #[rhai_fn(global, pure, name = "subcommand")]
    pub fn command_subcommand(command: &mut Command, subcommand: Command) -> Command {
        super::Command(command.0.clone().subcommand(subcommand.0))
    }

    #[rhai_fn(global, pure)]
    pub fn subcommand_required(command: &mut Command, required: bool) -> Command {
        super::Command(command.0.clone().subcommand_required(required))
    }

    #[rhai_fn(global, pure)]
    pub fn arg_required_else_help(command: &mut Command, help: bool) -> Command {
        super::Command(command.0.clone().arg_required_else_help(help))
    }

    /// The arguments as the command takes them, or else a Stopped thrown for its help or mistake.
    #[rhai_fn(global, pure, return_raw)]
    pub fn try_get_matches_from(
        command: &mut Command,
        arguments: Array,
    ) -> Result<ArgMatches, Box<EvalAltResult>> {
        declared_soundly(&command.0).map_err(Error::Declaration)?;
        let Arguments(arguments) = Arguments::try_from(arguments)?;
        command
            .0
            .clone()
            .bin_name(command.0.get_name().to_owned())
            .no_binary_name(true)
            .try_get_matches_from(arguments)
            .map(|matches| ArgMatches {
                command: command.0.clone(),
                matches,
            })
            .map_err(|error| {
                Box::new(EvalAltResult::ErrorRuntime(
                    Dynamic::from(super::Stopped(Arc::new(error))),
                    Position::NONE,
                ))
            })
    }

    /// Whether the flag was given.
    #[rhai_fn(global, pure, return_raw)]
    pub fn get_flag(matches: &mut ArgMatches, id: &str) -> Result<bool, Box<EvalAltResult>> {
        matches.declares(id)?;
        match matches.matches.try_get_one::<bool>(id) {
            Ok(Some(flag)) => Ok(*flag),
            Ok(None) | Err(_) => {
                Err(Error::Declaration(format!("argument {id:?} is not a flag")).into())
            }
        }
    }

    /// The value, or () when it was not given.
    #[rhai_fn(global, pure, return_raw)]
    pub fn get_one(matches: &mut ArgMatches, id: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        matches.declares(id)?;
        let Ok(value) = matches.matches.try_get_one::<String>(id) else {
            return Err(Error::Declaration(format!("argument {id:?} is a flag")).into());
        };
        Ok(value.cloned().map_or(Dynamic::UNIT, Dynamic::from))
    }

    /// The values, or () when none were given.
    #[rhai_fn(global, pure, return_raw)]
    pub fn get_many(matches: &mut ArgMatches, id: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        matches.declares(id)?;
        let Ok(values) = matches.matches.try_get_many::<String>(id) else {
            return Err(Error::Declaration(format!("argument {id:?} is a flag")).into());
        };
        Ok(values.map_or(Dynamic::UNIT, |values| {
            Dynamic::from_array(values.cloned().map(Dynamic::from).collect())
        }))
    }

    /// [name, matches] of the subcommand given, or () for none.
    #[rhai_fn(global, pure, name = "subcommand")]
    pub fn matched_subcommand(matches: &mut ArgMatches) -> Dynamic {
        let Some((name, subcommand_matches)) = matches.matches.subcommand() else {
            return Dynamic::UNIT;
        };
        let Some(command) = matches.command.find_subcommand(name) else {
            return Dynamic::UNIT;
        };
        Dynamic::from_array(vec![
            name.into(),
            Dynamic::from(ArgMatches {
                command: command.clone(),
                matches: subcommand_matches.clone(),
            }),
        ])
    }

    /// The help, or the mistake, as clap prints it.
    #[rhai_fn(global, pure, name = "to_string", name = "to_debug")]
    pub fn stopped_text(stopped: &mut Stopped) -> String {
        stopped.to_string()
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
