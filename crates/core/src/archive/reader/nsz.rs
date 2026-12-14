use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::archive::listing::Contents;
use crate::archive::process;
use crate::archive::reader::{Reader, Request, TEMP_PREFIX, file_name};
use crate::archive::temp;
use crate::archive::{Error, Result};

const EXTRACTED_EXTENSION: &str = "nsp";

fn extracted_name(archive: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(file_name(archive)?).with_extension(EXTRACTED_EXTENSION))
}

#[derive(Debug)]
pub struct Nsz;

impl Reader for Nsz {
    fn check(&self) -> Result<()> {
        process::require("nsz")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        Ok(Contents::named([extracted_name(archive)?
            .as_os_str()
            .as_bytes()
            .to_owned()]))
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        request.keeping_existing()?;
        let directory = request.directory()?;
        let target = directory.join(extracted_name(request.archive)?);
        if target.exists() {
            return Err(Error::AlreadyExists { path: target });
        }
        let scratch = temp::dir(directory, file_name(directory)?, TEMP_PREFIX)?;

        let mut command = Command::new("nsz");
        command
            .arg("-D")
            .arg(process::prefixed("--output=", scratch.path().as_os_str()))
            .arg(request.archive)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = command.spawn().map_err(|source| Error::Spawn {
            command: "nsz".to_owned(),
            source,
        })?;
        // When the prod keys are missing, nsz reports it and then waits for enter.
        let mut stdin = child.stdin.take().ok_or_else(|| Error::NoStdin {
            command: "nsz".to_owned(),
        })?;
        let _ = stdin.write_all(b"\n");
        drop(stdin);
        let output = child.wait_with_output().map_err(|source| Error::Wait {
            command: "nsz".to_owned(),
            source,
        })?;
        if !output.status.success() {
            return Err(Error::FailedWith {
                command: format!("{command:?}"),
                status: output.status,
                detail: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
            });
        }

        let entry = fs::read_dir(scratch.path())
            .map_err(|source| Error::List {
                path: scratch.path().to_owned(),
                source,
            })?
            .next()
            .ok_or(Error::NszNoOutput)?
            .map_err(|source| Error::List {
                path: scratch.path().to_owned(),
                source,
            })?;
        if target.exists() {
            return Err(Error::AlreadyExists { path: target });
        }
        fs::rename(entry.path(), &target).map_err(|source| Error::Move { target, source })
    }
}
