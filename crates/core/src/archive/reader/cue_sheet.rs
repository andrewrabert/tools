use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::archive::listing::Contents;
use crate::archive::password::Password;
use crate::archive::reader::{Reader, Request, TEMP_PREFIX, file_name};
use crate::archive::temp;
use crate::archive::{Error, Result};
use crate::cue::extract::Options;
use crate::cue::{self, Datatype};

const CHUNK_PREFIX: &str = "chunk";
const MERGED_NAME: &str = "merged";

/// The suffix [`cue::extract::tracks`] gives a track of `datatype`, with audio as WAV.
fn suffix(datatype: &Datatype) -> Result<&'static str> {
    match datatype {
        Datatype::Audio => Ok(".wav"),
        Datatype::Mode1_2352 | Datatype::Mode2_2352 => Ok(".iso"),
        Datatype::Cdg
        | Datatype::Mode1_2048
        | Datatype::Mode2_2336
        | Datatype::Cdi2336
        | Datatype::Cdi2352 => Err(Error::UnsupportedTrack {
            datatype: datatype.to_string(),
        }),
    }
}

/// The cue sheet, once every file it names exists.
fn sheet(cue: &Path) -> Result<cue::CueSheet> {
    let data = fs::read(cue).map_err(|source| Error::Read {
        path: cue.to_owned(),
        source,
    })?;
    let sheet = cue::CueSheet::new(&data).map_err(|source| Error::ParseCueSheet {
        path: cue.to_owned(),
        source,
    })?;
    for file in data_files(cue, &sheet)? {
        if !file.is_file() {
            return Err(Error::MissingDataFile { path: file });
        }
    }
    Ok(sheet)
}

/// The files the sheet names, relative to the sheet's directory.
fn data_files(cue: &Path, sheet: &cue::CueSheet) -> Result<BTreeSet<PathBuf>> {
    let parent = cue.parent().ok_or_else(|| Error::NoParent {
        path: cue.to_owned(),
    })?;
    Ok(sheet
        .files()
        .iter()
        .map(|file| parent.join(file.filename()))
        .collect())
}

fn content_name(cue: &Path) -> Result<String> {
    match (cue.file_stem(), cue.extension()) {
        (Some(stem), Some(extension)) if extension.eq_ignore_ascii_case(cue::EXTENSION) => stem
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| Error::NotUtf8 {
                path: cue.to_owned(),
            }),
        _ => Err(Error::NotCueSheet {
            path: cue.to_owned(),
        }),
    }
}

#[derive(Debug)]
pub struct CueSheet;

impl Reader for CueSheet {
    fn check(&self) -> Result<()> {
        Ok(())
    }

    fn contents(&self, cue: &Path) -> Result<Contents> {
        let name = content_name(cue)?;
        let sheet = sheet(cue)?;
        let numbered = sheet.tracks().len() > 1;
        let mut names = Vec::new();
        for (index, track) in sheet.tracks().iter().enumerate() {
            let suffix = suffix(track.datatype())?;
            names.push(if numbered {
                format!("{name}{:02}{suffix}", index + 1).into_bytes()
            } else {
                format!("{name}{suffix}").into_bytes()
            });
        }
        Ok(Contents::named(names))
    }

    fn volumes(&self, cue: &Path, password: Option<&Password>) -> Result<Vec<PathBuf>> {
        if password.is_some() {
            return Err(Error::CueSheetPassword);
        }
        let mut volumes = vec![cue.to_owned()];
        volumes.extend(data_files(cue, &sheet(cue)?)?);
        Ok(volumes)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.every_member()?;
        request.keeping_existing()?;
        request.without_password()?;
        let directory = request.directory()?;
        let cue = request.archive;
        let name = content_name(cue)?;
        let data_files = data_files(cue, &sheet(cue)?)?;
        let scratch = temp::dir(directory, file_name(directory)?, TEMP_PREFIX)?;

        let (source_bin, source_cue) =
            if let (Some(data_file), 1) = (data_files.first(), data_files.len()) {
                (data_file.clone(), cue.to_owned())
            } else {
                cue::bin::merge(cue, Some(scratch.path()), MERGED_NAME)?;
                (
                    scratch.path().join(format!("{MERGED_NAME}.bin")),
                    scratch
                        .path()
                        .join(format!("{MERGED_NAME}.{}", cue::EXTENSION)),
                )
            };
        cue::extract::tracks(
            &source_bin,
            &source_cue,
            scratch.path().join(CHUNK_PREFIX).as_os_str(),
            Options {
                wav: true,
                ..Options::default()
            },
        )?;

        let mut produced = Vec::new();
        for entry in fs::read_dir(scratch.path()).map_err(|source| Error::List {
            path: scratch.path().to_owned(),
            source,
        })? {
            let entry = entry.map_err(|source| Error::List {
                path: scratch.path().to_owned(),
                source,
            })?;
            produced.push(entry.path());
        }

        let mut moves = Vec::new();
        for source in &produced {
            let chunk_name = file_name(source)?.to_string_lossy();
            let mut target_name = OsString::from(&name);
            if produced.len() == 1 {
                if let Some(extension) = source.extension() {
                    target_name.push(".");
                    target_name.push(extension);
                }
            } else if let Some(numbered) = chunk_name.strip_prefix(CHUNK_PREFIX) {
                target_name.push(numbered);
            } else {
                continue;
            }
            let target = directory.join(target_name);
            if target.exists() {
                return Err(Error::AlreadyExists { path: target });
            }
            moves.push((source, target));
        }
        for (source, target) in moves {
            fs::rename(source, &target).map_err(|error| Error::Move {
                target,
                source: error,
            })?;
        }
        Ok(())
    }
}
