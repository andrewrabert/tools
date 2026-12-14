use std::path::Path;
use std::process::{Command, Stdio};

use crate::archive::Result;
use crate::archive::listing::{self, Contents};
use crate::archive::process;
use crate::archive::reader::{Reader, Request};

#[derive(Debug)]
pub struct Unsquashfs;

impl Reader for Unsquashfs {
    fn check(&self) -> Result<()> {
        process::require("unsquashfs")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let output = process::capture(
            Command::new("unsquashfs")
                .arg("-lc")
                .arg(archive)
                .stderr(Stdio::null()),
        )?;
        Ok(Contents::named(
            listing::lines(&output).into_iter().map(<[u8]>::to_vec),
        ))
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.every_member()?;
        request.without_password()?;
        process::run(
            Command::new("unsquashfs")
                // unsquashfs refuses an existing destination, even an empty one, without -force
                .args(["-quiet", "-force", "-dest"])
                .arg(request.directory()?)
                .arg(request.archive),
        )
    }
}
