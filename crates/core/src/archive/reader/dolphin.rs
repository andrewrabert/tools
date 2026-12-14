use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::archive::listing::{self, Contents};
use crate::archive::process;
use crate::archive::reader::{Reader, Request, file_name};
use crate::archive::{Error, Overwrite, Result};

const DISC_IMAGE_EXTENSION: &str = "gcm";
const NAME_FIELD: usize = 3;

fn disc_image_name(archive: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(file_name(archive)?).with_extension(DISC_IMAGE_EXTENSION))
}

#[derive(Debug)]
pub struct DolphinGcm;

impl Reader for DolphinGcm {
    fn check(&self) -> Result<()> {
        process::require("dolphin-tool")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let output = process::capture(
            Command::new("dolphin-tool")
                .args(["extract", "--list", "--input"])
                .arg(archive),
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
        process::run(
            Command::new("dolphin-tool")
                .args(["extract", "--quiet", "--input"])
                .arg(request.archive)
                .arg("--output")
                .arg(request.directory()?)
                .arg(request.archive)
                .stdin(Stdio::null())
                .stdout(Stdio::null()),
        )
    }
}

#[derive(Debug)]
pub struct DolphinRvz;

impl Reader for DolphinRvz {
    fn check(&self) -> Result<()> {
        process::require("dolphin-tool")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        Ok(Contents::named([disc_image_name(archive)?
            .as_os_str()
            .as_bytes()
            .to_owned()]))
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        let target = request.directory()?.join(disc_image_name(request.archive)?);
        if target.is_file() {
            match request.overwrite {
                Overwrite::Replace => fs::remove_file(&target).map_err(|source| Error::Remove {
                    path: target.clone(),
                    source,
                })?,
                Overwrite::Keep => return Err(Error::AlreadyExists { path: target }),
            }
        }
        process::run(
            Command::new("dolphin-tool")
                .args(["convert", "--format=iso"])
                .arg(process::prefixed("--input=", request.archive.as_os_str()))
                .arg(process::prefixed("--output=", target.as_os_str()))
                .stdout(Stdio::null()),
        )
    }
}
