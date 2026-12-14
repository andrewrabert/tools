use std::fs::{self, File, Permissions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::LazyLock;

use regex::bytes::Regex;
use zip::ZipArchive;
use zip::read::{ArchiveOffset, Config};

use crate::archive::listing::Contents;
use crate::archive::reader::{Reader, Request};
use crate::archive::{Error, Result};

const GAME_PREFIX: &str = "data/noarch/";
const PERMISSION_BITS: u32 = 0o7777;
const SCRIPT_HEAD_LENGTH: u64 = 10240;

static SCRIPT_LINE_COUNT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"offset=`head -n (\d+) "\$0""#).expect("valid regex"));
static SETUP_ARCHIVE_SIZE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"filesizes="(\d+)""#).expect("valid regex"));

fn captured_number(pattern: &Regex, text: &[u8]) -> Option<u64> {
    let digits = pattern.captures(text)?.get(1)?.as_bytes();
    std::str::from_utf8(digits).ok()?.parse().ok()
}

// The installer is a shell script, then the MojoSetup archive whose size the script records,
// then the zip of game data.
fn game_data_offset(installer: &mut File) -> Result<u64> {
    let mut head = Vec::new();
    installer
        .by_ref()
        .take(SCRIPT_HEAD_LENGTH)
        .read_to_end(&mut head)
        .map_err(Error::Io)?;
    let line_count = captured_number(&SCRIPT_LINE_COUNT, &head).ok_or(Error::ScriptLength)?;

    installer.seek(SeekFrom::Start(0)).map_err(Error::Io)?;
    let mut reader = BufReader::new(installer);
    let mut script = Vec::new();
    for _ in 0..line_count {
        reader.read_until(b'\n', &mut script).map_err(Error::Io)?;
    }
    let setup_archive_size =
        captured_number(&SETUP_ARCHIVE_SIZE, &script).ok_or(Error::SetupArchiveSize)?;
    Ok(script.len() as u64 + setup_archive_size)
}

fn open(installer: &Path) -> Result<ZipArchive<File>> {
    let mut file = File::open(installer).map_err(|source| Error::Open {
        path: installer.to_owned(),
        source,
    })?;
    let offset = game_data_offset(&mut file).map_err(|source| Error::LocateGameData {
        installer: installer.to_owned(),
        source: Box::new(source),
    })?;
    let config = Config {
        archive_offset: ArchiveOffset::Known(offset),
    };
    ZipArchive::with_config(config, file).map_err(|source| Error::Zip {
        path: installer.to_owned(),
        source,
    })
}

#[derive(Debug)]
pub struct GogLinux;

impl Reader for GogLinux {
    fn check(&self) -> Result<()> {
        Ok(())
    }

    fn contents(&self, installer: &Path) -> Result<Contents> {
        let archive = open(installer)?;
        let mut names = Vec::new();
        for name in archive.file_names() {
            let name = name.map_err(|source| Error::Zip {
                path: installer.to_owned(),
                source,
            })?;
            if let Some(name) = name.strip_prefix(GAME_PREFIX)
                && !name.is_empty()
            {
                names.push(name.as_bytes().to_vec());
            }
        }
        Ok(Contents::named(names))
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        request.keeping_existing()?;
        let directory = request.directory()?;
        let mut archive = open(request.archive)?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|source| Error::Zip {
                path: request.archive.to_owned(),
                source,
            })?;
            let Some(enclosed) = entry.enclosed_name() else {
                continue;
            };
            let Ok(local) = enclosed.strip_prefix(GAME_PREFIX) else {
                continue;
            };
            if local.as_os_str().is_empty() {
                continue;
            }
            let target = directory.join(local);
            if entry.is_dir() {
                fs::create_dir_all(&target).map_err(|source| Error::Create {
                    path: target.clone(),
                    source,
                })?;
            } else {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|source| Error::Create {
                        path: parent.to_owned(),
                        source,
                    })?;
                }
                let mut output = File::create(&target).map_err(|source| Error::Create {
                    path: target.clone(),
                    source,
                })?;
                io::copy(&mut entry, &mut output).map_err(|source| Error::Write {
                    path: target.clone(),
                    source,
                })?;
            }
            if let Some(mode) = entry.unix_mode().filter(|mode| *mode != 0) {
                fs::set_permissions(&target, Permissions::from_mode(mode & PERMISSION_BITS))
                    .map_err(|source| Error::SetMode {
                        path: target,
                        source,
                    })?;
            }
        }
        Ok(())
    }
}
