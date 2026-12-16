//! Running programs.

use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{ExitStatus, Stdio};

use rune::runtime::{Bytes, Protocol, Value, VmResult};
use rune::{Any, ContextError, Module, vm_panic, vm_try};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::arguments::Arguments;
use crate::contents::Contents;
use crate::error::Error;

/// What shells add to the number of the signal that ended a program, for its exit code.
const SIGNAL_EXIT_CODE: i32 = 128;

/// Where a program's stdout or stderr goes.
#[derive(Any, Debug, Clone, Copy)]
#[rune(item = ::process)]
enum Output {
    /// Where the script's own goes.
    #[rune(constructor)]
    Inherit,
    #[rune(constructor)]
    Discard,
    /// To the script, as text.
    #[rune(constructor)]
    Capture,
    /// To the script, as bytes.
    #[rune(constructor)]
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

enum Stdin {
    Inherit,
    Contents(Contents),
}

enum OnFailure {
    Err,
    Complete,
}

/// A program to run, and how.
#[derive(Any)]
#[rune(item = ::process)]
struct Command {
    program: tokio::process::Command,
    /// The program and its arguments as a shell would take them, for messages.
    line: String,
    stdin: Stdin,
    stdout: Output,
    stderr: Output,
    on_failure: OnFailure,
}

impl Command {
    #[rune::function(keep, path = Self::new)]
    fn new(program: &str, Arguments(arguments): Arguments) -> Result<Self, Error> {
        let words = std::iter::once(program).chain(arguments.iter().map(String::as_str));
        let line = shlex::try_join(words).map_err(|_| Error::CommandLine(program.to_owned()))?;
        let mut command = tokio::process::Command::new(program);
        // A script that stops waiting for a program, as `select` does, is done with it.
        command.args(arguments).kill_on_drop(true);
        Ok(Self {
            program: command,
            line,
            stdin: Stdin::Inherit,
            stdout: Output::Inherit,
            stderr: Output::Inherit,
            on_failure: OnFailure::Err,
        })
    }

    #[rune::function(keep)]
    fn cwd(mut self, directory: &str) -> Self {
        self.program.current_dir(directory);
        self
    }

    #[rune::function(keep)]
    fn env(mut self, name: &str, value: &str) -> Self {
        self.program.env(name, value);
        self
    }

    #[rune::function(keep)]
    fn env_remove(mut self, name: &str) -> Self {
        self.program.env_remove(name);
        self
    }

    #[rune::function(keep)]
    fn stdin(mut self, contents: Contents) -> Self {
        self.stdin = Stdin::Contents(contents);
        self
    }

    #[rune::function(keep)]
    const fn stdout(mut self, output: Output) -> Self {
        self.stdout = output;
        self
    }

    #[rune::function(keep)]
    const fn stderr(mut self, output: Output) -> Self {
        self.stderr = output;
        self
    }

    #[rune::function(keep)]
    const fn allow_failure(mut self) -> Self {
        self.on_failure = OnFailure::Complete;
        self
    }

    #[rune::function(keep)]
    async fn capture(self) -> Result<Completed, Error> {
        self.stdout(Output::Capture).complete().await
    }

    #[rune::function(keep)]
    async fn run(self) -> Result<Completed, Error> {
        self.complete().await
    }

    async fn complete(self) -> Result<Completed, Error> {
        let Self {
            program,
            line,
            stdin,
            stdout,
            stderr,
            on_failure,
        } = self;
        let finished = match finish(program, stdin, stdout, stderr).await {
            Ok(finished) => finished,
            Err(source) => {
                return Err(Error::Run {
                    command: line,
                    source,
                });
            }
        };
        let completed = Completed {
            exit_code: exit_code(finished.status).into(),
            stdout: Captured::decode(stdout, finished.stdout, &line)?,
            stderr: Captured::decode(stderr, finished.stderr, &line)?,
        };
        match on_failure {
            OnFailure::Err if completed.exit_code != 0 => Err(Error::Exit {
                command: line,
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

struct Finished {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Runs `command` to its end, giving it `stdin` while taking its output, so neither waits for the
/// other.
async fn finish(
    mut command: tokio::process::Command,
    stdin: Stdin,
    stdout: Output,
    stderr: Output,
) -> io::Result<Finished> {
    let stdin = match stdin {
        Stdin::Inherit => {
            command.stdin(Stdio::inherit());
            None
        }
        Stdin::Contents(contents) => {
            command.stdin(Stdio::piped());
            Some(contents)
        }
    };
    command.stdout(stdout).stderr(stderr);
    // What the script printed so far comes before what the program prints.
    io::stdout().flush()?;
    let mut child = command.spawn()?;

    let program_stdin = child.stdin.take();
    let program_stdout = child.stdout.take();
    let program_stderr = child.stderr.take();
    let (fed, stdout, stderr, status) = tokio::join!(
        async move {
            if let (Some(mut program), Some(Contents(contents))) = (program_stdin, stdin) {
                match program.write_all(&contents).await {
                    // The program ended, or closed stdin, without reading all of it.
                    Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {}
                    written => written?,
                }
            }
            Ok::<_, io::Error>(())
        },
        read_to_end(program_stdout),
        read_to_end(program_stderr),
        child.wait(),
    );
    fed?;
    Ok(Finished {
        status: status?,
        stdout: stdout?,
        stderr: stderr?,
    })
}

async fn read_to_end(stream: Option<impl AsyncRead + Unpin>) -> io::Result<Vec<u8>> {
    let mut contents = Vec::new();
    if let Some(mut stream) = stream {
        stream.read_to_end(&mut contents).await?;
    }
    Ok(contents)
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
enum Captured {
    Nothing,
    Text(String),
    Bytes(Vec<u8>),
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

    fn value(&self, stream: &str) -> VmResult<Value> {
        VmResult::Ok(match self {
            Self::Nothing => vm_panic!(format!("{stream} was not captured")),
            Self::Text(text) => vm_try!(rune::to_value(text.clone())),
            Self::Bytes(bytes) => {
                vm_try!(rune::to_value(vm_try!(Bytes::try_from(bytes.clone()))))
            }
        })
    }
}

/// A program that has ended.
#[derive(Any)]
#[rune(item = ::process)]
struct Completed {
    #[rune(get, copy)]
    exit_code: i64,
    stdout: Captured,
    stderr: Captured,
}

impl Completed {
    #[rune::function(keep)]
    fn stdout_lines(&self) -> VmResult<Vec<String>> {
        match &self.stdout {
            Captured::Text(text) => VmResult::Ok(text.lines().map(str::to_owned).collect()),
            Captured::Nothing | Captured::Bytes(_) => {
                vm_panic!("stdout was not captured as text")
            }
        }
    }
}

/// Where `PATH` has `program`.
#[rune::function]
fn find(program: &str) -> Result<Option<String>, Error> {
    match which::which(program) {
        Ok(path) => crate::path::text(path).map(Some),
        Err(which::Error::CannotFindBinaryPath) => Ok(None),
        Err(error) => Err(Error::Run {
            command: program.to_owned(),
            source: io::Error::other(error),
        }),
    }
}

/// Programs.
#[rune::module(::process)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.ty::<Output>()?;
    module.ty::<Command>()?;
    module.function_meta(Command::new__meta)?;
    module.function_meta(Command::cwd__meta)?;
    module.function_meta(Command::env__meta)?;
    module.function_meta(Command::env_remove__meta)?;
    module.function_meta(Command::stdin__meta)?;
    module.function_meta(Command::stdout__meta)?;
    module.function_meta(Command::stderr__meta)?;
    module.function_meta(Command::allow_failure__meta)?;
    module.function_meta(Command::capture__meta)?;
    module.function_meta(Command::run__meta)?;
    module.ty::<Completed>()?;
    module.field_function(&Protocol::GET, "stdout", |completed: &Completed| {
        completed.stdout.value("stdout")
    })?;
    module.field_function(&Protocol::GET, "stderr", |completed: &Completed| {
        completed.stderr.value("stderr")
    })?;
    module.function_meta(Completed::stdout_lines__meta)?;
    module.function_meta(find)?;
    Ok(module)
}
