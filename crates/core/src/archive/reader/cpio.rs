use std::path::Path;
use std::process::Command;

use crate::archive::Result;
use crate::archive::listing::{self, Contents};
use crate::archive::process;
use crate::archive::reader::{Reader, Request};

#[derive(Debug)]
pub struct Cpio;

impl Reader for Cpio {
    fn check(&self) -> Result<()> {
        process::require("cpio")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let output = process::capture(
            Command::new("cpio")
                // --quiet drops the trailing block count
                .args(["--list", "--no-absolute-filenames", "--quiet", "--file"])
                .arg(archive),
        )?;
        Ok(Contents::named(
            listing::lines(&output).into_iter().map(<[u8]>::to_vec),
        ))
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        request.keeping_existing()?;
        process::run(
            Command::new("cpio")
                .args(["--extract", "--directory"])
                .arg(request.directory()?)
                .args([
                    "--make-directories",
                    "--no-absolute-filenames",
                    "--preserve-modification-time",
                    "--file",
                ])
                .arg(request.archive),
        )
    }
}
