//! Running programs.

use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{ExitStatus, Stdio};
use std::thread;

use rhai::Blob;
use rhai::INT;
// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

use crate::arguments::Arguments;
use crate::contents::Contents;
use crate::error::Error;

/// What shells add to the number of the signal that ended a program, for its exit code.
const SIGNAL_EXIT_CODE: i32 = 128;

/// Where a program's stdout or stderr goes.
#[derive(Debug, Clone, Copy)]
pub enum Output {
    /// Where the script's own goes.
    Inherit,
    Discard,
    /// To the script, as text.
    Capture,
    /// To the script, as a blob.
    CaptureBytes,
}

impl From<Output> for Stdio {
    fn from(output: Output) -> Self {
        match output {
            Output::Inherit => Self::inherit(),
            Output::Discard => Self::null(),
            Output::Capture | Output::CaptureBytes => Self::piped(),
        }
    }
}

#[derive(Clone, Copy)]
enum OnFailure {
    Err,
    Complete,
}

/// A program to run, and how.
#[derive(Clone)]
pub struct Command {
    program: String,
    arguments: Vec<String>,
    /// The program and its arguments as a shell would take them, for messages.
    line: String,
    directory: Option<String>,
    /// Each variable to set, or to remove when it has no value.
    environment: Vec<(String, Option<String>)>,
    stdin: Option<Contents>,
    stdout: Output,
    stderr: Output,
    on_failure: OnFailure,
}

impl Command {
    fn new(program: &str, Arguments(arguments): Arguments) -> Result<Self, Error> {
        let words = std::iter::once(program).chain(arguments.iter().map(String::as_str));
        let line = shlex::try_join(words).map_err(|_| Error::CommandLine(program.to_owned()))?;
        Ok(Self {
            program: program.to_owned(),
            arguments,
            line,
            directory: None,
            environment: Vec::new(),
            stdin: None,
            stdout: Output::Inherit,
            stderr: Output::Inherit,
            on_failure: OnFailure::Err,
        })
    }

    fn complete(self) -> Result<Completed, Error> {
        let mut program = std::process::Command::new(&self.program);
        program.args(&self.arguments);
        if let Some(directory) = &self.directory {
            program.current_dir(directory);
        }
        for (name, value) in &self.environment {
            match value {
                Some(value) => program.env(name, value),
                None => program.env_remove(name),
            };
        }
        program
            .stdin(if self.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::inherit()
            })
            .stdout(self.stdout)
            .stderr(self.stderr);
        let failed = |source| Error::Run {
            command: self.line.clone(),
            source,
        };
        // What the script printed so far comes before what the program prints.
        io::stdout().flush().map_err(failed)?;
        let mut child = program.spawn().map_err(failed)?;
        // Fed by another thread, so neither the program nor the script waits for the other.
        let feeding = child
            .stdin
            .take()
            .zip(self.stdin.clone())
            .map(|(mut pipe, contents)| {
                thread::spawn(move || match pipe.write_all(contents.as_ref()) {
                    // The program ended, or closed stdin, without reading all of it.
                    Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
                    written => written,
                })
            });
        let finished = child.wait_with_output().map_err(failed)?;
        if let Some(feeding) = feeding {
            feeding
                .join()
                .expect("writing to a pipe does not panic")
                .map_err(failed)?;
        }
        let completed = Completed {
            exit_code: exit_code(finished.status).into(),
            stdout: Captured::decode(self.stdout, finished.stdout, &self.line)?,
            stderr: Captured::decode(self.stderr, finished.stderr, &self.line)?,
        };
        match self.on_failure {
            OnFailure::Err if completed.exit_code != 0 => Err(Error::Exit {
                command: self.line,
                exit_code: completed.exit_code,
                stderr: match completed.stderr {
                    Captured::Text(text) => text.trim().to_owned(),
                    Captured::Nothing | Captured::Bytes(_) => String::new(),
                },
            }),
            OnFailure::Err | OnFailure::Complete => Ok(completed),
        }
    }
}

/// The program's exit code, or for one a signal ended, what a shell gives.
fn exit_code(status: ExitStatus) -> i32 {
    status.code().unwrap_or_else(|| {
        SIGNAL_EXIT_CODE
            + status
                .signal()
                .expect("a program that has ended without an exit code was ended by a signal")
    })
}

/// What the script took of a program's output.
#[derive(Clone)]
enum Captured {
    Nothing,
    Text(String),
    Bytes(Blob),
}

impl Captured {
    fn decode(output: Output, contents: Vec<u8>, line: &str) -> Result<Self, Error> {
        Ok(match output {
            Output::Inherit | Output::Discard => Self::Nothing,
            Output::Capture => {
                Self::Text(
                    String::from_utf8(contents).map_err(|_| Error::OutputEncoding {
                        command: line.to_owned(),
                    })?,
                )
            }
            Output::CaptureBytes => Self::Bytes(contents),
        })
    }

    fn value(&self, stream: &'static str) -> Result<Dynamic, Box<EvalAltResult>> {
        match self {
            Self::Nothing => Err(Error::NotCaptured(stream).into()),
            Self::Text(text) => Ok(text.clone().into()),
            Self::Bytes(bytes) => Ok(Dynamic::from_blob(bytes.clone())),
        }
    }
}

/// A program that has ended.
#[derive(Clone)]
pub struct Completed {
    exit_code: INT,
    stdout: Captured,
    stderr: Captured,
}

/// Exit code passed to `process::exit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exit(pub u8);

/// Running external programs and exiting the script.
#[export_module]
pub mod functions {
    use rhai::INT;
    use std::io;

    use rhai::Array;

    use super::{Captured, Exit, OnFailure};
    use crate::arguments::Arguments;
    use crate::contents::Contents;
    use crate::error::Error;

    /// Where a program's stdout or stderr goes: `INHERIT`, where the script's own goes; `DISCARD`;
    /// `CAPTURE`, to the script as text; or `CAPTURE_BYTES`, to the script as a blob.
    pub type Output = super::Output;
    /// A program to run, and how; a program fails the script when it exits with other than 0.
    pub type Command = super::Command;
    /// A program that has ended.
    pub type Completed = super::Completed;

    pub const INHERIT: Output = Output::Inherit;
    pub const DISCARD: Output = Output::Discard;
    pub const CAPTURE: Output = Output::Capture;
    pub const CAPTURE_BYTES: Output = Output::CaptureBytes;

    /// The program, found in PATH unless it has a /, with its arguments.
    #[rhai_fn(return_raw)]
    pub fn command(program: &str, arguments: Array) -> Result<Command, Box<EvalAltResult>> {
        Ok(Command::new(program, Arguments::try_from(arguments)?)?)
    }

    /// Exits the script immediately from any depth with CODE (0..=255). Prints nothing and
    /// bypasses `catch`.
    #[rhai_fn(return_raw)]
    pub fn exit(code: INT) -> Result<(), Box<EvalAltResult>> {
        let code = u8::try_from(code).map_err(|_| Error::ExitCode(code))?;
        // Unlike `EvalAltResult::Exit`, this also prevents `main` from running after top-level code.
        Err(EvalAltResult::ErrorTerminated(Dynamic::from(Exit(code)), Position::NONE).into())
    }

    /// Where PATH has the program, or ().
    #[rhai_fn(return_raw)]
    pub fn find(program: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        match which::which(program) {
            Ok(path) => Ok(crate::path::text(path)?.into()),
            Err(which::Error::CannotFindBinaryPath) => Ok(Dynamic::UNIT),
            Err(error) => Err(Error::Run {
                command: program.to_owned(),
                source: io::Error::other(error),
            }
            .into()),
        }
    }

    /// Runs the program in the directory.
    #[rhai_fn(global, pure)]
    pub fn cwd(command: &mut Command, directory: &str) -> Command {
        let mut command = command.clone();
        command.directory = Some(directory.to_owned());
        command
    }

    /// Runs the program with the variable set.
    #[rhai_fn(global, pure)]
    pub fn env(command: &mut Command, name: &str, value: &str) -> Command {
        let mut command = command.clone();
        command
            .environment
            .push((name.to_owned(), Some(value.to_owned())));
        command
    }

    /// Runs the program without the variable.
    #[rhai_fn(global, pure)]
    pub fn env_remove(command: &mut Command, name: &str) -> Command {
        let mut command = command.clone();
        command.environment.push((name.to_owned(), None));
        command
    }

    /// Feeds CONTENTS, a string or a blob, to the program's stdin.
    #[rhai_fn(global, pure, return_raw)]
    pub fn stdin(command: &mut Command, contents: Dynamic) -> Result<Command, Box<EvalAltResult>> {
        let mut command = command.clone();
        command.stdin = Some(Contents::try_from(contents)?);
        Ok(command)
    }

    #[rhai_fn(global, pure)]
    pub fn stdout(command: &mut Command, output: Output) -> Command {
        let mut command = command.clone();
        command.stdout = output;
        command
    }

    #[rhai_fn(global, pure)]
    pub fn stderr(command: &mut Command, output: Output) -> Command {
        let mut command = command.clone();
        command.stderr = output;
        command
    }

    /// Completes whatever the program exits with.
    #[rhai_fn(global, pure)]
    pub fn allow_failure(command: &mut Command) -> Command {
        let mut command = command.clone();
        command.on_failure = OnFailure::Complete;
        command
    }

    /// Runs the program with its stdout captured as text.
    #[rhai_fn(global, pure, return_raw)]
    pub fn capture(command: &mut Command) -> Result<Completed, Box<EvalAltResult>> {
        let mut command = command.clone();
        command.stdout = Output::Capture;
        Ok(command.complete()?)
    }

    /// Runs the program and waits for it to end.
    #[rhai_fn(global, pure, return_raw)]
    pub fn run(command: &mut Command) -> Result<Completed, Box<EvalAltResult>> {
        Ok(command.clone().complete()?)
    }

    /// For a program a signal ended, 128 and the signal's number, as a shell gives.
    #[rhai_fn(get = "exit_code", pure)]
    pub const fn exit_code(completed: &mut Completed) -> INT {
        completed.exit_code
    }

    /// The captured stdout; throws when it was not captured.
    #[rhai_fn(get = "stdout", pure, return_raw)]
    pub fn completed_stdout(completed: &mut Completed) -> Result<Dynamic, Box<EvalAltResult>> {
        completed.stdout.value("stdout")
    }

    /// The captured stderr; throws when it was not captured.
    #[rhai_fn(get = "stderr", pure, return_raw)]
    pub fn completed_stderr(completed: &mut Completed) -> Result<Dynamic, Box<EvalAltResult>> {
        completed.stderr.value("stderr")
    }

    /// The lines of the stdout captured as text.
    #[rhai_fn(global, pure, return_raw)]
    pub fn stdout_lines(completed: &mut Completed) -> Result<Array, Box<EvalAltResult>> {
        match &completed.stdout {
            Captured::Text(text) => Ok(text.lines().map(|line| line.to_owned().into()).collect()),
            Captured::Nothing | Captured::Bytes(_) => {
                Err(Error::NotCapturedAsText("stdout").into())
            }
        }
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
