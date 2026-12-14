use std::fs::File;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::archive::listing::Contents;
use crate::archive::process;
use crate::archive::reader::{Destination, Reader, Request, file_stem};
use crate::archive::{Error, Overwrite, Result};

fn contents(archive: &Path) -> Result<Contents> {
    Ok(Contents::named([file_stem(archive)?.as_bytes().to_owned()]))
}

fn to_destination(command: &mut Command, request: &Request) -> Result<()> {
    request.every_member()?;
    match request.destination {
        Destination::Directory(directory) => {
            let target = directory.join(file_stem(request.archive)?);
            let output = File::create(&target).map_err(|source| Error::Open {
                path: target,
                source,
            })?;
            command.stdout(output);
        }
        Destination::Stream(fd) => {
            let output = fd.try_clone().map_err(Error::DuplicateOutput)?;
            command.stdout(output);
        }
    }
    process::run(command)
}

#[derive(Debug)]
pub struct Gzip;

impl Reader for Gzip {
    fn check(&self) -> Result<()> {
        process::require("gzip")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        contents(archive)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.keeping_existing()?;
        to_destination(
            Command::new("gzip")
                .args(["-d", "-c", "--"])
                .arg(request.archive),
            request,
        )
    }
}

#[derive(Debug)]
pub struct Pigz;

impl Reader for Pigz {
    fn check(&self) -> Result<()> {
        process::require("pigz")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        contents(archive)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.keeping_existing()?;
        to_destination(
            Command::new("pigz")
                .args(["-d", "-k", "-c", "--"])
                .arg(request.archive),
            request,
        )
    }
}

#[derive(Debug)]
pub struct Bzip2;

impl Reader for Bzip2 {
    fn check(&self) -> Result<()> {
        process::require("bzip2")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        contents(archive)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.keeping_existing()?;
        to_destination(
            Command::new("bzip2")
                .args(["-d", "-c", "--"])
                .arg(request.archive),
            request,
        )
    }
}

#[derive(Debug)]
pub struct Pbzip2;

impl Reader for Pbzip2 {
    fn check(&self) -> Result<()> {
        process::require("pbzip2")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        contents(archive)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.keeping_existing()?;
        to_destination(
            Command::new("pbzip2")
                .args(["-d", "-c", "--"])
                .arg(request.archive),
            request,
        )
    }
}

#[derive(Debug)]
pub struct Xz;

impl Reader for Xz {
    fn check(&self) -> Result<()> {
        process::require("xz")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        contents(archive)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.keeping_existing()?;
        to_destination(
            Command::new("xz")
                .args(["-d", "-c", "--"])
                .arg(request.archive),
            request,
        )
    }
}

#[derive(Debug)]
pub struct Brotli;

impl Reader for Brotli {
    fn check(&self) -> Result<()> {
        process::require("brotli")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        contents(archive)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        let mut command = Command::new("brotli");
        command.args(["--decompress", "--stdout"]);
        if matches!(request.overwrite, Overwrite::Replace) {
            command.arg("--force");
        }
        to_destination(command.arg("--").arg(request.archive), request)
    }
}

#[derive(Debug)]
pub struct Pixz;

impl Reader for Pixz {
    fn check(&self) -> Result<()> {
        process::require("pixz")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        contents(archive)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        request.keeping_existing()?;
        let target = request.directory()?.join(file_stem(request.archive)?);
        process::run(
            Command::new("pixz")
                .args(["-d", "-k", "--"])
                .arg(request.archive)
                .arg(target),
        )
    }
}

#[derive(Debug)]
pub struct Lz4;

impl Reader for Lz4 {
    fn check(&self) -> Result<()> {
        process::require("lz4")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        contents(archive)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        let target = request.directory()?.join(file_stem(request.archive)?);
        let mut command = Command::new("lz4");
        command.arg("-d");
        if matches!(request.overwrite, Overwrite::Replace) {
            command.arg("-f");
        }
        process::run(
            command
                .arg("--")
                .arg(request.archive)
                .arg(target)
                .stdin(Stdio::null()),
        )
    }
}

#[derive(Debug)]
pub struct Zstd;

impl Reader for Zstd {
    fn check(&self) -> Result<()> {
        process::require("zstd")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        contents(archive)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        let mut command = Command::new("zstd");
        command
            .args(["-d", "--quiet", "--output-dir-flat"])
            .arg(request.directory()?);
        if matches!(request.overwrite, Overwrite::Replace) {
            command.arg("-f");
        }
        process::run(command.arg("--").arg(request.archive))
    }
}
