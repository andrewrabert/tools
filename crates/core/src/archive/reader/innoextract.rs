use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::archive::listing::{self, Contents};
use crate::archive::password::Password;
use crate::archive::process;
use crate::archive::reader::{Destination, Reader, Request};
use crate::archive::{Error, Result};

const MD5_HEX_LENGTH: usize = 32;
const SHA1_HEX_LENGTH: usize = 40;
const GOG_INSTALLER_PREFIX: &str = "setup_";

fn listed_name(line: &[u8]) -> Result<&[u8]> {
    let &[size, hash_type, hash, name] = listing::split_fields(line, 3).as_slice() else {
        return Ok(line);
    };
    let is_size = std::str::from_utf8(size).is_ok_and(|size| size.parse::<u64>().is_ok());
    let hash_length = match hash_type {
        b"MD5" => MD5_HEX_LENGTH,
        b"SHA-1" => SHA1_HEX_LENGTH,
        _ => return Ok(line),
    };
    if !is_size {
        return Ok(line);
    }
    if hash.len() != hash_length {
        return Err(Error::InnoextractChecksum {
            line: String::from_utf8_lossy(line).into_owned(),
        });
    }
    Ok(name)
}

#[derive(Debug)]
pub struct Innoextract;

impl Reader for Innoextract {
    fn check(&self) -> Result<()> {
        process::require("innoextract")?;
        // unrar unpacks the .bin volumes of GOG installers
        process::require("unrar")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let output = process::capture(
            Command::new("innoextract")
                // --gog is harmless for other installers, and --silent is what upstream recommends
                // for parsable output: https://github.com/dscharrer/innoextract/issues/78
                .args([
                    "--gog",
                    "--exclude-temp",
                    "--silent",
                    "--list-checksums",
                    "--list-sizes",
                    "--",
                ])
                .arg(archive)
                .stderr(Stdio::null()),
        )?;
        let mut names = Vec::new();
        for line in listing::lines(&output) {
            names.push(if line.ends_with(b"/") {
                line.to_vec()
            } else {
                listed_name(line)?.to_vec()
            });
        }
        Ok(Contents::named(names))
    }

    fn volumes(&self, archive: &Path, password: Option<&Password>) -> Result<Vec<PathBuf>> {
        if password.is_some() {
            return Err(Error::PasswordUnsupported);
        }
        let mut volumes = vec![archive.to_owned()];
        let is_gog_installer = archive
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name.starts_with(GOG_INSTALLER_PREFIX)
                    && Path::new(name)
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            });
        if let (true, Some(stem)) = (is_gog_installer, archive.file_stem()) {
            for number in 1u64.. {
                let mut name = stem.to_owned();
                name.push(format!("-{number}.bin"));
                let volume = archive.with_file_name(name);
                if !volume.is_file() {
                    break;
                }
                volumes.push(volume);
            }
        }
        Ok(volumes)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.keeping_existing()?;
        let mut command = Command::new("innoextract");
        command.args(["--silent", "--gog", "--exclude-temp", "--extract"]);

        if !request.members.is_empty() {
            let contents = self.contents(request.archive)?;
            for member in request.members {
                if !contents.contains(member.as_bytes()) {
                    return Err(Error::NotIncluded {
                        member: member.clone(),
                    });
                }
                command.arg("--include").arg(format!("/{member}"));
            }
        }

        match request.destination {
            Destination::Directory(directory) => process::run(
                command
                    .arg("--output-dir")
                    .arg(directory)
                    .arg(request.archive),
            ),
            Destination::Stream(fd) => {
                let [member] = request.members else {
                    return Err(Error::OneMemberToStdout);
                };
                let scratch = tempfile::tempdir().map_err(Error::TempDir)?;
                process::run(
                    command
                        .arg("--output-dir")
                        .arg(scratch.path())
                        .arg(request.archive),
                )?;
                let extracted = scratch.path().join(member);
                let mut source = File::open(&extracted).map_err(|error| Error::Open {
                    path: extracted,
                    source: error,
                })?;
                let mut output = File::from(fd.try_clone().map_err(Error::DuplicateOutput)?);
                io::copy(&mut source, &mut output).map_err(Error::WriteStdout)?;
                Ok(())
            }
        }
    }
}
