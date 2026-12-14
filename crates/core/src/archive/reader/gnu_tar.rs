use std::path::Path;
use std::process::{Command, Stdio};

use crate::archive::listing::{self, Contents};
use crate::archive::process;
use crate::archive::reader::{Destination, Reader, Request};
use crate::archive::{Error, Overwrite, Result};

#[derive(Debug)]
pub struct GnuTar;

impl Reader for GnuTar {
    fn check(&self) -> Result<()> {
        let version = process::capture(Command::new("tar").arg("--version"))?;
        let is_gnu = listing::lines(&version)
            .first()
            .is_some_and(|line| String::from_utf8_lossy(line).contains("GNU tar"));
        if !is_gnu {
            return Err(Error::NotGnuTar);
        }
        Ok(())
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let output = process::capture(
            Command::new("tar")
                .arg("tf")
                .arg(archive)
                .arg("--force-local")
                .stderr(Stdio::null()),
        )?;
        Ok(Contents::named(
            listing::lines(&output).into_iter().map(<[u8]>::to_vec),
        ))
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        let mut command = Command::new("tar");
        command.arg("xf").arg(request.archive).arg("--force-local");
        match request.destination {
            Destination::Stream(fd) => {
                let output = fd.try_clone().map_err(Error::DuplicateOutput)?;
                command.arg("--to-stdout").stdout(output)
            }
            Destination::Directory(directory) => {
                command.arg(process::prefixed("--one-top-level=", directory.as_os_str()))
            }
        };
        command.arg(match request.overwrite {
            Overwrite::Replace => "--overwrite",
            Overwrite::Keep => "--keep-old-files",
        });
        process::run(command.args(request.members))
    }
}
