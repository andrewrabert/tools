use std::path::Path;
use std::process::{Command, Stdio};

use crate::archive::listing::{self, Contents};
use crate::archive::process;
use crate::archive::reader::{Reader, Request};
use crate::archive::{Overwrite, Result};

const NAME_FIELD: usize = 3;
// -O: the encoding of DOS, Windows and OS/2 names; -I: of every other name
const ENCODINGS: [&str; 4] = ["-O", "UTF-8", "-I", "UTF-8"];

#[derive(Debug)]
pub struct Unzip;

impl Reader for Unzip {
    fn check(&self) -> Result<()> {
        process::require("unzip")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let output = process::capture(
            Command::new("unzip")
                .args(ENCODINGS)
                .args(["-qq", "-l"])
                .arg(archive)
                .stderr(Stdio::piped()),
        )?;
        Ok(Contents::named(
            listing::lines(&output)
                .into_iter()
                .filter_map(|line| listing::split_fields(line, NAME_FIELD).pop())
                .map(<[u8]>::to_vec),
        ))
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        let mut command = Command::new("unzip");
        command
            .args(ENCODINGS)
            .args(["-qq", "-d"])
            .arg(request.directory()?);
        if matches!(request.overwrite, Overwrite::Replace) {
            command.arg("-o");
        }
        process::capture(command.arg(request.archive).stdin(Stdio::null()))?;
        Ok(())
    }
}
