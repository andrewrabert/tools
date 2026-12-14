use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::archive::listing::{self, Contents};
use crate::archive::password::Password;
use crate::archive::process;
use crate::archive::reader::{Reader, Request};
use crate::archive::{Error, Overwrite, Result};

const VOLUME_PREFIX: &str = "Archive: ";

#[derive(Debug)]
pub struct Unrar;

impl Reader for Unrar {
    fn check(&self) -> Result<()> {
        process::require("unrar")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let output = process::capture(Command::new("unrar").args(["vb", "-v", "--"]).arg(archive))?;
        Ok(Contents::named(
            listing::lines(&output).into_iter().map(<[u8]>::to_vec),
        ))
    }

    fn volumes(&self, archive: &Path, _password: Option<&Password>) -> Result<Vec<PathBuf>> {
        let output = process::capture(Command::new("unrar").args(["vt", "-v", "--"]).arg(archive))?;
        let output = String::from_utf8(output).map_err(Error::UnrarName)?;
        let parent = archive.parent().ok_or_else(|| Error::NoParent {
            path: archive.to_owned(),
        })?;
        Ok(output
            .lines()
            .filter_map(|line| line.strip_prefix(VOLUME_PREFIX))
            .map(|name| parent.join(name.trim_start()))
            .collect())
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.every_member()?;
        let mut command = Command::new("unrar");
        command.args(["x", "-idc", "-idd", "-idn", "-idp", "-idq"]);
        if matches!(request.overwrite, Overwrite::Replace) {
            command.arg("-o+");
        }
        if let Some(password) = request.password {
            command.arg(format!("-p{}", password.as_str()));
        }
        process::run(
            command
                .arg("--")
                .arg(request.archive)
                .arg(request.directory()?)
                .stdin(Stdio::null()),
        )
    }
}
