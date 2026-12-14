use std::env;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};

use crate::archive::{Error, Result};

#[must_use]
pub fn installed(program: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|dir| {
        dir.join(program)
            .metadata()
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    })
}

/// # Errors
/// Returns an error if `program` is not an executable file in a `PATH` directory.
pub fn require(program: &str) -> Result<()> {
    if !installed(program) {
        return Err(Error::NotInstalled {
            program: program.to_owned(),
        });
    }
    Ok(())
}

#[must_use]
pub fn prefixed(prefix: &str, value: &OsStr) -> OsString {
    let mut argument = OsString::from(prefix);
    argument.push(value);
    argument
}

/// # Errors
/// Returns an error if `command` cannot be run or exits unsuccessfully.
pub fn run(command: &mut Command) -> Result<()> {
    let status = command.status().map_err(|source| Error::Spawn {
        command: format!("{command:?}"),
        source,
    })?;
    if !status.success() {
        return Err(Error::Failed {
            command: format!("{command:?}"),
            status,
        });
    }
    Ok(())
}

/// # Errors
/// Returns an error if `command` cannot be run or exits unsuccessfully.
pub fn capture(command: &mut Command) -> Result<Vec<u8>> {
    let output = command
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Spawn {
            command: format!("{command:?}"),
            source,
        })?
        .wait_with_output()
        .map_err(|source| Error::Wait {
            command: format!("{command:?}"),
            source,
        })?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(match detail.trim() {
            "" => Error::Failed {
                command: format!("{command:?}"),
                status: output.status,
            },
            detail => Error::FailedWith {
                command: format!("{command:?}"),
                status: output.status,
                detail: detail.to_owned(),
            },
        });
    }
    Ok(output.stdout)
}

/// # Errors
/// Returns an error if `command` cannot be run, does not take all of `input`, or exits
/// unsuccessfully.
pub fn feed(command: &mut Command, input: &[u8]) -> Result<()> {
    let mut child = command
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Spawn {
            command: format!("{command:?}"),
            source,
        })?;
    let mut stdin = child.stdin.take().ok_or_else(|| Error::NoStdin {
        command: format!("{command:?}"),
    })?;
    let written = stdin.write_all(input);
    drop(stdin);
    let status = child.wait().map_err(|source| Error::Wait {
        command: format!("{command:?}"),
        source,
    })?;
    written.map_err(|source| Error::Feed {
        command: format!("{command:?}"),
        source,
    })?;
    if !status.success() {
        return Err(Error::Failed {
            command: format!("{command:?}"),
            status,
        });
    }
    Ok(())
}
