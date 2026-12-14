use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::archive::listing::{self, Contents};
use crate::archive::process;
use crate::archive::reader::{Reader, Request};
use crate::archive::{Error, Overwrite, Result};

const TABLE_HEADER: &[u8] = b"Date    Time     Packed      Size  Ratio  File";
const TABLE_FOOTER: &[u8] = b"listed:";
const NAME_FIELD: usize = 5;

#[derive(Debug)]
pub struct Unace;

impl Reader for Unace {
    fn check(&self) -> Result<()> {
        process::require("unace")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let output = process::capture(Command::new("unace").arg("l").arg(archive))?;
        let lines: Vec<&[u8]> = listing::lines(&output)
            .into_iter()
            .map(<[u8]>::trim_ascii)
            .collect();
        let header = lines
            .iter()
            .position(|line| line.starts_with(TABLE_HEADER))
            .ok_or(Error::UnaceOutput)?;
        let Some((footer, rows)) = lines[header + 1..].split_last() else {
            return Err(Error::UnaceOutput);
        };
        if !footer.starts_with(TABLE_FOOTER) {
            return Err(Error::UnaceOutput);
        }
        Ok(Contents::named(
            rows.iter()
                .filter_map(|row| listing::split_fields(row, NAME_FIELD).pop())
                .map(<[u8]>::to_vec),
        ))
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.every_member()?;
        request.without_password()?;
        let directory = request.directory()?;
        let mut command = Command::new("unace");
        command.arg("x");
        if matches!(request.overwrite, Overwrite::Replace) {
            command.arg("-o");
        }
        let mut target = OsString::from(directory);
        if !directory.as_os_str().as_encoded_bytes().ends_with(b"/") {
            target.push("/");
        }
        process::run(
            command
                .arg(request.archive)
                .arg(target)
                // unace only extracts into its working directory
                .current_dir(directory)
                .stdout(Stdio::null()),
        )
    }
}
