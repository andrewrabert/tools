//! Disc dumps on disk: a directory of image files, an image file, or an archive of one.
use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use digest_io::IoWrapper;
use sha1::{Digest, Sha1};
use tempfile::TempDir;

use crate::dirs;
use crate::tools::archive;
use crate::tools::redump_verifier::recorded::Records;
use crate::tools::redump_verifier::source::{Source, utf8_name};

/// Disc images: `.gcm` is a `GameCube` image, and `.rawiso` one `DiscImageCreator` and unscrambler
/// write for `GameCube`.
const ISO_SUFFIXES: [&str; 4] = [".iso", ".mdf", ".gcm", ".rawiso"];
const ISO: &str = ".iso";
const BIN: &str = ".bin";
const CUE: &str = ".cue";
const TAR_ZST: &str = ".tar.zst";
/// Archives whose contents file-hash-recorder must have recorded.
const RECORDED_ARCHIVE_SUFFIXES: [&str; 2] = [".7z", ".rvz"];
/// The archive a dump directory may hold in place of its files.
const DUMP_ARCHIVE: &str = "dump.tar.zst";
/// Tracks a dumping program writes that redump does not list.
const IGNORED_ENDINGS: [&str; 6] = [
    " (track 0).bin",
    " (track 00).bin",
    " (track 1)(-lba).bin",
    " (track 01)(-lba).bin",
    " (track aa).bin",
    " (track a).bin",
];
const EXTRACT_PREFIX: &str = ".redump-verifier-";

/// Whether a file of this name holds the data of a dump, as redump lists its files.
pub fn is_dump_file(name: &str) -> bool {
    let name = name.to_lowercase();
    (name.ends_with(BIN) || has_suffix(&name, &ISO_SUFFIXES))
        && !IGNORED_ENDINGS.iter().any(|ending| name.ends_with(ending))
}

fn has_suffix(lowercase_name: &str, suffixes: &[&str]) -> bool {
    suffixes
        .iter()
        .any(|suffix| lowercase_name.ends_with(suffix))
}

/// Where the SHA-1 of a file comes from.
enum Sha1Source {
    Known(String),
    File(PathBuf),
}

pub struct Dump {
    /// The files at the top of the dump, by name.
    files: BTreeMap<String, Sha1Source>,
    /// The suffix the dump's redump name takes.
    pub suffix: &'static str,
    /// Where an archive was extracted to, removed when the dump is dropped.
    _extracted: Option<TempDir>,
}

impl Dump {
    /// The dump at `path`, or none when it is a directory that holds no dump.
    pub fn at(path: &Path, source: &Source) -> Result<Option<Self>> {
        if source.is_dir(path)? {
            return directory(path, source);
        }
        let name = utf8_name(path)?.to_lowercase();
        if has_suffix(&name, &ISO_SUFFIXES) {
            let files = BTreeMap::from([(name, Sha1Source::File(path.to_path_buf()))]);
            return Ok(Some(Dump {
                files,
                suffix: ISO,
                _extracted: None,
            }));
        }
        if let Some(suffix) = RECORDED_ARCHIVE_SUFFIXES
            .into_iter()
            .find(|suffix| name.ends_with(suffix))
        {
            let Some(recorded) = source.record(path)? else {
                bail!(
                    "{} has no current record of its contents; record it with file-hash-recorder",
                    path.display()
                );
            };
            let files = recorded
                .archive_contents
                .into_iter()
                .filter(|(name, _)| !name.contains('/'))
                .map(|(name, content)| (name, Sha1Source::Known(content.sha1)))
                .collect();
            return Ok(Some(Dump {
                files,
                suffix,
                _extracted: None,
            }));
        }
        if name.ends_with(TAR_ZST) {
            return tar_zst(path, source, TAR_ZST).map(Some);
        }
        bail!(
            "{} is not a disc image or an archive of one",
            path.display()
        )
    }

    /// The SHA-1 of the files redump would list for the dump, in the order of their names.
    pub fn sha1(&self, source: &Source) -> Result<Vec<(&str, String)>> {
        let mut names: Vec<&str> = self
            .files
            .keys()
            .map(String::as_str)
            .filter(|name| is_dump_file(name))
            .collect();
        if names.len() > 1 {
            let isos: Vec<&str> = names
                .iter()
                .copied()
                .filter(|name| name.to_lowercase().ends_with(ISO))
                .collect();
            if let [iso] = isos[..] {
                names = vec![iso];
            } else if let Some(name) = names
                .iter()
                .find(|name| !name.to_lowercase().ends_with(BIN))
            {
                bail!("unexpected file {name} beside other dump files");
            }
        }
        names
            .into_iter()
            .map(|name| {
                let sha1 = match &self.files[name] {
                    Sha1Source::Known(sha1) => sha1.to_lowercase(),
                    Sha1Source::File(path) => match source.record(path)? {
                        Some(recorded) => recorded.sha1.to_lowercase(),
                        None if source.reads_disk() => sha1_of(path)?,
                        None => bail!("{} is not recorded in a file_info.db", path.display()),
                    },
                };
                Ok((name, sha1))
            })
            .collect()
    }
}

fn directory(path: &Path, source: &Source) -> Result<Option<Dump>> {
    let files = source.files_in(path)?;
    let dump = match files.keys().map(String::as_str).collect::<Vec<_>>()[..] {
        [DUMP_ARCHIVE] => tar_zst(&files[DUMP_ARCHIVE], source, "")?,
        _ => Dump {
            files: files
                .into_iter()
                .map(|(name, path)| (name, Sha1Source::File(path)))
                .collect(),
            suffix: "",
            _extracted: None,
        },
    };
    Ok(holds_dump(dump.files.keys()).then_some(dump))
}

/// Whether these names hold a disc image, or a cue sheet and its tracks.
fn holds_dump<'a>(names: impl IntoIterator<Item = &'a String>) -> bool {
    let (mut iso, mut bin, mut cue) = (false, false, false);
    for name in names {
        let name = name.to_lowercase();
        iso |= has_suffix(&name, &ISO_SUFFIXES);
        bin |= name.ends_with(BIN);
        cue |= name.ends_with(CUE);
    }
    iso || (bin && cue)
}

/// The dump in a tar.zst archive: its recorded contents, or else its contents extracted.
fn tar_zst(path: &Path, source: &Source, suffix: &'static str) -> Result<Dump> {
    if let Some(recorded) = source.record(path)?
        && !recorded.archive_contents.is_empty()
    {
        let files = recorded
            .archive_contents
            .into_iter()
            .filter(|(name, _)| !name.contains('/'))
            .map(|(name, content)| (name, Sha1Source::Known(content.sha1)))
            .collect();
        return Ok(Dump {
            files,
            suffix,
            _extracted: None,
        });
    }
    if !source.reads_disk() {
        bail!(
            "{} has no recorded contents in a file_info.db",
            path.display()
        );
    }
    // The home directory holds a large dump where a tmpfs /tmp may not.
    let name = path
        .file_name()
        .with_context(|| format!("{} has no file name", path.display()))?;
    let extracted = archive::temp::dir(&dirs::home()?, name, EXTRACT_PREFIX)?;
    archive::extract_to(path, extracted.path())?;
    let files = Source::Disk(Records::None)
        .files_in(extracted.path())?
        .into_iter()
        .map(|(name, path)| (name, Sha1Source::File(path)))
        .collect();
    Ok(Dump {
        files,
        suffix,
        _extracted: Some(extracted),
    })
}

fn sha1_of(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = IoWrapper(Sha1::new());
    io::copy(&mut file, &mut hasher).with_context(|| format!("reading {}", path.display()))?;
    Ok(hex::encode(hasher.0.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_files_leave_out_tracks_redump_does_not_list() {
        assert!(is_dump_file("Game (USA) (Track 01).bin"));
        assert!(is_dump_file("Game (USA).ISO"));
        assert!(is_dump_file("Game (USA).rawiso"));
        assert!(!is_dump_file("Game (USA).cue"));
        assert!(!is_dump_file("Game (USA) (Track 0).bin"));
        assert!(!is_dump_file("Game (USA) (Track 01)(-LBA).bin"));
        assert!(!is_dump_file("Game (USA) (Track AA).bin"));
    }

    #[test]
    fn a_dump_is_an_image_or_a_cue_sheet_with_tracks() {
        let names = |names: &[&str]| {
            names
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>()
        };
        assert!(holds_dump(&names(&["a.iso"])));
        assert!(holds_dump(&names(&["a.cue", "a.bin"])));
        assert!(!holds_dump(&names(&["a.bin"])));
        assert!(!holds_dump(&names(&["notes.txt"])));
    }
}
