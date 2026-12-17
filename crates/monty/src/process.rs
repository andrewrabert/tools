//! Running programs.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};

use monty_types::{CallArgs, MontyObject};
use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::arguments::{self, Contents};
use crate::error::Error;
use crate::filesystem::python_path;
use crate::machine::{Environment, Machine};

/// What shells add to the number of the signal that ended a program, for its exit code.
const SIGNAL_EXIT_CODE: i32 = 128;

/// What scripts call each [`Output`], which is read back from its value.
pub const OUTPUTS: [(&str, &str); 3] = [
    ("CAPTURE", "capture"),
    ("CAPTURE_BYTES", "capture_bytes"),
    ("DISCARD", "discard"),
];

/// Where a program's stdout or stderr goes, when not where the script's own goes.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Output {
    /// To the script, as text.
    Capture,
    /// To the script, as bytes.
    CaptureBytes,
    Discard,
}

impl Output {
    fn stdio(output: Option<Self>) -> Stdio {
        match output {
            None => Stdio::inherit(),
            Some(Self::Discard) => Stdio::null(),
            Some(Self::Capture | Self::CaptureBytes) => Stdio::piped(),
        }
    }
}

/// A program to run, and how.
#[derive(Deserialize)]
#[expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe code is what tokio::join expands to"
)]
#[serde(deny_unknown_fields)]
pub struct Run {
    command: Vec<String>,
    /// Whether a nonzero exit code is an error, which it is unless this is false.
    check: Option<bool>,
    cwd: Option<PathBuf>,
    /// Set on top of the script's environment.
    env: Option<BTreeMap<String, String>>,
    stdin: Option<Contents>,
    stdout: Option<Output>,
    stderr: Option<Output>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Find {
    program: String,
}

/// The path of a program on PATH, or None.
pub fn find(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let Find { program } = arguments::read(arguments)?;
    let directories = machine.environment.get("PATH");
    which::which_in_global(program, directories)
        .ok()
        .and_then(|mut found| found.next())
        .map_or_else(|| Ok(MontyObject::none()), python_path)
}

/// The command that runs this script again, for sudo or env to run with more arguments.
pub fn this_script(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    arguments::none(arguments)?;
    let rerun = machine.rerun.clone().ok_or(Error::NoScriptFile)?;
    Ok(MontyObject::list(
        rerun.into_iter().map(MontyObject::string),
    ))
}

impl Run {
    pub fn read(arguments: &CallArgs) -> Result<Self, Error> {
        arguments::read_gathered(arguments)
    }

    /// Runs the program to its end, giving it stdin while taking its output, so neither waits for
    /// the other.
    pub async fn complete(self, environment: Environment) -> Result<MontyObject, Error> {
        let line = shlex::try_join(self.command.iter().map(String::as_str))
            .map_err(|_| Error::CommandLine(self.command.join(" ")))?;
        let (program, arguments) = self.command.split_first().ok_or(Error::NoCommand)?;
        let mut command = Command::new(program);
        command
            .args(arguments)
            .env_clear()
            .envs(environment.0)
            .envs(self.env.unwrap_or_default())
            .stdin(if self.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::inherit()
            })
            .stdout(Output::stdio(self.stdout))
            .stderr(Output::stdio(self.stderr))
            // A script that ends without waiting for a program is done with it.
            .kill_on_drop(true);
        if let Some(directory) = &self.cwd {
            // Otherwise a missing directory reads as a missing program.
            std::fs::metadata(directory).map_err(Error::path(directory))?;
            command.current_dir(directory);
        }
        let failed = |source| Error::Run {
            command: line.clone(),
            source,
        };
        // What the script printed so far comes before what the program prints.
        io::stdout().flush().map_err(failed)?;
        let mut child = command.spawn().map_err(failed)?;
        let stdin = child.stdin.take();
        let contents = self.stdin;
        let (fed, output) = tokio::join!(
            async move {
                match (stdin, contents) {
                    (Some(mut stdin), Some(Contents(contents))) => {
                        match stdin.write_all(&contents).await {
                            // The program ended, or closed stdin, without reading all of it.
                            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
                            written => written,
                        }
                    }
                    _ => Ok(()),
                }
            },
            child.wait_with_output()
        );
        fed.map_err(failed)?;
        let output = output.map_err(failed)?;
        let exit_code = exit_code(output.status);
        if exit_code != 0 && self.check != Some(false) {
            return Err(Error::Exit {
                command: line,
                exit_code,
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }
        Ok(MontyObject::named_tuple(
            "Completed",
            ["exit_code", "stdout", "stderr"],
            [
                MontyObject::int(exit_code.into()),
                captured(self.stdout, output.stdout, &line)?,
                captured(self.stderr, output.stderr, &line)?,
            ],
        ))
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

/// What the script gets of a program's output: None unless it captures it.
fn captured(output: Option<Output>, contents: Vec<u8>, line: &str) -> Result<MontyObject, Error> {
    match output {
        None | Some(Output::Discard) => Ok(MontyObject::none()),
        Some(Output::CaptureBytes) => Ok(MontyObject::bytes(contents)),
        Some(Output::Capture) => String::from_utf8(contents)
            .map(MontyObject::string)
            .map_err(|_| Error::OutputEncoding(line.to_owned())),
    }
}
