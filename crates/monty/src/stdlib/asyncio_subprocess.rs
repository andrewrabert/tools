//! What `asyncio_subprocess.py` starts programs with.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};

use monty_types::{CallArgs, MontyObject, MontyUuid};
use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

use crate::arguments::{self, Contents};
use crate::error::Error;
use crate::machine::Environment;

pub const NAME: &str = "_asyncio_subprocess";
pub const SPAWN: &str = "_asyncio_subprocess.spawn";
pub const COMMUNICATE: &str = "_asyncio_subprocess.communicate";

/// The programs that a script has started and not waited for yet, by process ID.
#[derive(Default)]
pub struct Programs(HashMap<u32, Child>);

/// Where a program's stdin, stdout or stderr is, when not where the script's own is.
#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "i64")]
enum Stream {
    Pipe,
    DevNull,
}

impl TryFrom<i64> for Stream {
    type Error = String;

    fn try_from(value: i64) -> Result<Self, String> {
        match value {
            -1 => Ok(Self::Pipe),
            -3 => Ok(Self::DevNull),
            _ => Err(format!("{value} is neither PIPE nor DEVNULL")),
        }
    }
}

impl Stream {
    fn stdio(stream: Option<Self>) -> Stdio {
        match stream {
            None => Stdio::inherit(),
            Some(Self::Pipe) => Stdio::piped(),
            Some(Self::DevNull) => Stdio::null(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spawn {
    command: Vec<String>,
    stdin: Option<Stream>,
    stdout: Option<Stream>,
    stderr: Option<Stream>,
    cwd: Option<PathBuf>,
    /// All of the program's environment, or None for that of the script.
    env: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Communicate {
    pid: u32,
    input: Option<Contents>,
}

/// The module, as an import gives it.
pub fn module() -> MontyObject {
    MontyObject::module(
        NAME,
        MontyUuid::from_u128(99),
        [
            (
                MontyObject::string("spawn"),
                MontyObject::function(SPAWN, None),
            ),
            (
                MontyObject::string("communicate"),
                MontyObject::async_function(COMMUNICATE, None),
            ),
        ],
    )
}

impl Programs {
    /// Starts a program, giving its process ID.
    pub fn spawn(
        &mut self,
        environment: &Environment,
        arguments: &CallArgs,
    ) -> Result<MontyObject, Error> {
        let spawn: Spawn = arguments::read(arguments)?;
        let (program, rest) = spawn
            .command
            .split_first()
            .ok_or_else(|| Error::Arguments("there is no program to run".to_owned()))?;
        let mut command = Command::new(program);
        command
            .args(rest)
            .env_clear()
            .stdin(Stream::stdio(spawn.stdin))
            .stdout(Stream::stdio(spawn.stdout))
            .stderr(Stream::stdio(spawn.stderr))
            // A script that ends without waiting for a program is done with it.
            .kill_on_drop(true);
        match spawn.env {
            Some(env) => command.envs(env),
            None => command.envs(&environment.0),
        };
        if let Some(directory) = &spawn.cwd {
            // Otherwise a missing directory reads as a missing program.
            std::fs::read_dir(directory).map_err(Error::path(directory))?;
            command.current_dir(directory);
        }
        // What the script printed so far comes before what the program prints.
        io::stdout().flush().map_err(Error::path(program))?;
        let child = command.spawn().map_err(Error::path(program))?;
        let pid = child.id().expect("it has not been waited for");
        self.0.insert(pid, child);
        Ok(MontyObject::int(pid.into()))
    }

    /// Gives a program its stdin while taking its output, so neither waits for the other, then
    /// gives its return code and output.
    pub fn communicate(
        &mut self,
        arguments: &CallArgs,
    ) -> Result<impl Future<Output = Result<MontyObject, Error>> + Send + use<>, Error> {
        let Communicate { pid, input } = arguments::read(arguments)?;
        let mut child = self
            .0
            .remove(&pid)
            .ok_or_else(|| Error::Arguments(format!("process {pid} has been waited for")))?;
        let stdin = child.stdin.take();
        let (has_stdout, has_stderr) = (child.stdout.is_some(), child.stderr.is_some());
        let fed = async move {
            match (stdin, input) {
                (Some(mut stdin), Some(Contents(input))) => {
                    match stdin.write_all(&input).await {
                        // The program ended, or closed stdin, without reading all of it.
                        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
                        written => written,
                    }
                }
                _ => Ok(()),
            }
        };
        Ok(async move {
            let (fed, output) = tokio::join!(fed, child.wait_with_output());
            let failed = |source| Error::Program { pid, source };
            fed.map_err(failed)?;
            let output = output.map_err(failed)?;
            let piped = |is_piped, contents: Vec<u8>| {
                if is_piped {
                    MontyObject::bytes(contents)
                } else {
                    MontyObject::none()
                }
            };
            Ok(MontyObject::tuple([
                MontyObject::int(returncode(output.status).into()),
                piped(has_stdout, output.stdout),
                piped(has_stderr, output.stderr),
            ]))
        })
    }
}

/// The program's exit code, or the negative number of the signal that ended it.
fn returncode(status: ExitStatus) -> i32 {
    status.code().unwrap_or_else(|| {
        -status
            .signal()
            .expect("a program that has ended without an exit code was ended by a signal")
    })
}
