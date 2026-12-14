use std::path::Path;
use std::process::Command;

use crate::archive::Result;
use crate::archive::listing::{self, Contents};
use crate::archive::process;
use crate::archive::reader::{Reader, Request};

const HEADER_LINES: usize = 2;
const NAME_FIELD: usize = 6;

#[derive(Debug)]
pub struct Cabextract;

impl Reader for Cabextract {
    fn check(&self) -> Result<()> {
        process::require("cabextract")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let output = process::capture(
            Command::new("cabextract")
                .args(["--list", "--quiet", "--"])
                .arg(archive),
        )?;
        Ok(Contents::named(
            listing::lines(&output)
                .into_iter()
                .skip(HEADER_LINES)
                .filter_map(|line| listing::split_fields(line, NAME_FIELD).pop())
                .map(<[u8]>::to_vec),
        ))
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        request.keeping_existing()?;
        process::run(
            Command::new("cabextract")
                .args(["--quiet", "--directory"])
                .arg(request.directory()?)
                .arg("--")
                .arg(request.archive),
        )
    }
}
