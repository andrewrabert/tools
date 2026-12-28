//! A port of binmerge by Chris Putnam (<https://github.com/putnam/binmerge>).
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{self, Path, PathBuf};

use crate::cue::{self, Command, CueSheet, CueSheetError, Filetype, Time};

const BIN_EXTENSION: &str = "bin";
const SCRATCH_PREFIX: &str = ".cue-tool-";

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Resolve {
        path: PathBuf,
        source: io::Error,
    },
    NoParent {
        path: PathBuf,
    },
    Open {
        path: PathBuf,
        source: io::Error,
    },
    Read {
        path: PathBuf,
        source: io::Error,
    },
    Create {
        path: PathBuf,
        source: io::Error,
    },
    Write {
        path: PathBuf,
        source: io::Error,
    },
    Remove {
        path: PathBuf,
        source: io::Error,
    },
    Move {
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
    Scratch {
        dir: PathBuf,
        source: io::Error,
    },
    Sheet {
        cuefile: PathBuf,
        source: Box<Self>,
    },
    CueSheet(CueSheetError),
    NameNotUtf8 {
        cuefile: PathBuf,
    },
    NotFileName {
        basename: String,
    },
    AlreadyExists {
        path: PathBuf,
    },
    Unlisted {
        target: PathBuf,
        cuefile: PathBuf,
    },
    ByteCount {
        cuefile: PathBuf,
        new_bytes: u64,
        old_bytes: u64,
    },
    FileCount {
        cuefile: PathBuf,
        count: usize,
    },
    EndedEarly {
        path: PathBuf,
        missing: u64,
    },
    NotBinary {
        filename: String,
        filetype: String,
    },
    SectorSizes,
    PartialSector {
        path: PathBuf,
        size: u64,
        sector_size: u64,
    },
    PastLastTime {
        frames: u64,
    },
    NoIndex {
        track: u8,
    },
    LeadIn {
        sector: u64,
        path: PathBuf,
    },
    TrackPastEnd {
        track: u8,
        start: u64,
        path: PathBuf,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resolve { path, .. } => write!(f, "resolving {}", path.display()),
            Self::NoParent { path } => write!(f, "{} has no parent", path.display()),
            Self::Open { path, .. } => write!(f, "opening {}", path.display()),
            Self::Read { path, .. } => write!(f, "reading {}", path.display()),
            Self::Create { path, .. } => write!(f, "creating {}", path.display()),
            Self::Write { path, .. } => write!(f, "writing {}", path.display()),
            Self::Remove { path, .. } => write!(f, "removing {}", path.display()),
            Self::Move { from, to, .. } => {
                write!(f, "moving {} to {}", from.display(), to.display())
            }
            Self::Scratch { dir, .. } => write!(f, "creating a directory in {}", dir.display()),
            Self::Sheet { cuefile, .. } => write!(f, "{}", cuefile.display()),
            Self::CueSheet(source) => fmt::Display::fmt(source, f),
            Self::NameNotUtf8 { cuefile } => {
                write!(f, "the name of {} is not UTF-8", cuefile.display())
            }
            Self::NotFileName { basename } => write!(f, "{basename:?} is not a file name"),
            Self::AlreadyExists { path } => write!(f, "{} already exists", path.display()),
            Self::Unlisted { target, cuefile } => write!(
                f,
                "{} already exists and is not a file of {}",
                target.display(),
                cuefile.display()
            ),
            Self::ByteCount {
                cuefile,
                new_bytes,
                old_bytes,
            } => write!(
                f,
                "the new bin files of {} hold {new_bytes} bytes, not the {old_bytes} of the old",
                cuefile.display()
            ),
            Self::FileCount { cuefile, count } => write!(
                f,
                "{} lists {count} files; splitting needs exactly one",
                cuefile.display()
            ),
            Self::EndedEarly { path, missing } => {
                write!(f, "{} ended {missing} bytes early", path.display())
            }
            Self::NotBinary { filename, filetype } => {
                write!(f, "{filename:?} is {filetype}, not BINARY")
            }
            Self::SectorSizes => f.write_str(
                "the tracks have differing sector sizes, so one bin file cannot hold them all",
            ),
            Self::PartialSector {
                path,
                size,
                sector_size,
            } => write!(
                f,
                "{} is {size} bytes, not a multiple of the {sector_size}-byte sector",
                path.display()
            ),
            Self::PastLastTime { frames } => write!(f, "{frames} frames is past 99:59:74"),
            Self::NoIndex { track } => write!(f, "track {track} has no INDEX"),
            Self::LeadIn { sector, path } => write!(
                f,
                "the first track starts at sector {sector}, not at the start of {}; --lead-in chooses \
         what becomes of the sectors before it",
                path.display()
            ),
            Self::TrackPastEnd { track, start, path } => write!(
                f,
                "track {track} starts at sector {start}, past the end of {}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Resolve { source, .. }
            | Self::Open { source, .. }
            | Self::Read { source, .. }
            | Self::Create { source, .. }
            | Self::Write { source, .. }
            | Self::Remove { source, .. }
            | Self::Move { source, .. }
            | Self::Scratch { source, .. } => Some(source),
            Self::NoParent { .. }
            | Self::NameNotUtf8 { .. }
            | Self::NotFileName { .. }
            | Self::AlreadyExists { .. }
            | Self::Unlisted { .. }
            | Self::ByteCount { .. }
            | Self::FileCount { .. }
            | Self::EndedEarly { .. }
            | Self::NotBinary { .. }
            | Self::SectorSizes
            | Self::PartialSector { .. }
            | Self::PastLastTime { .. }
            | Self::NoIndex { .. }
            | Self::LeadIn { .. }
            | Self::TrackPastEnd { .. } => None,
            Self::Sheet { source, .. } => Some(source.as_ref()),
            Self::CueSheet(source) => std::error::Error::source(source),
        }
    }
}

impl From<CueSheetError> for Error {
    fn from(source: CueSheetError) -> Self {
        Self::CueSheet(source)
    }
}

/// What becomes of the sectors before the first INDEX of the first track when splitting.
#[derive(Clone, Copy)]
pub enum LeadIn {
    /// Refuse to split
    Error,
    /// Keep them at the start of the first track's file
    FirstTrack,
    /// Leave them out
    Discard,
}

#[derive(Clone, Copy)]
pub enum Operation {
    Merge,
    Split(LeadIn),
}

impl Operation {
    fn write(self, source: &Source, outdir: &Path, basename: &str) -> Result<Written> {
        match self {
            Self::Merge => merge_into(source, outdir, basename),
            Self::Split(lead_in) => split_into(source, outdir, basename, lead_in),
        }
    }
}

/// A cue sheet and the bin files it lists, which are in its directory.
struct Source {
    cuefile: PathBuf,
    dir: PathBuf,
    sheet: CueSheet,
    bins: Vec<BinFile>,
    sector_size: u64,
}

impl Source {
    fn read(cuefile: &Path) -> Result<Self> {
        let cuefile = path::absolute(cuefile).map_err(|source| Error::Resolve {
            path: cuefile.to_owned(),
            source,
        })?;
        let dir = cuefile
            .parent()
            .ok_or_else(|| Error::NoParent {
                path: cuefile.clone(),
            })?
            .to_owned();
        let data = fs::read(&cuefile).map_err(|source| Error::Read {
            path: cuefile.clone(),
            source,
        })?;
        let sheet = CueSheet::new(&data).map_err(|source| Error::Sheet {
            cuefile: cuefile.clone(),
            source: Box::new(Error::CueSheet(source)),
        })?;
        let bins = bin_files(&dir, &sheet)?;
        let sector_size = sector_size(&sheet).map_err(|source| Error::Sheet {
            cuefile: cuefile.clone(),
            source: Box::new(source),
        })?;
        Ok(Self {
            cuefile,
            dir,
            sheet,
            bins,
            sector_size,
        })
    }

    /// The file name of the sheet without its extension.
    fn name(&self) -> Result<&str> {
        self.cuefile
            .file_stem()
            .and_then(OsStr::to_str)
            .ok_or_else(|| Error::NameNotUtf8 {
                cuefile: self.cuefile.clone(),
            })
    }
}

pub struct Written {
    pub bins: Vec<PathBuf>,
    pub cue: PathBuf,
}

/// Where `<basename>.cue` goes in `outdir`, which must exist. Nothing may be there yet.
fn new_cue(outdir: &Path, basename: &str) -> Result<PathBuf> {
    if basename.is_empty()
        || Path::new(basename)
            .file_name()
            .is_none_or(|name| name != basename)
    {
        return Err(Error::NotFileName {
            basename: basename.to_owned(),
        });
    }
    let new_cue = outdir.join(format!("{basename}.{}", cue::EXTENSION));
    if new_cue.exists() {
        return Err(Error::AlreadyExists { path: new_cue });
    }
    Ok(new_cue)
}

/// Merges the bin files of `cuefile` into `<basename>.bin` with a `<basename>.cue` of corrected
/// offsets, in `outdir` or else the sheet's directory. Nothing is overwritten.
///
/// # Errors
/// Returns an error if the sheet or its bin files cannot be read, or the merged files cannot be
/// written.
pub fn merge(cuefile: &Path, outdir: Option<&Path>, basename: &str) -> Result<()> {
    let source = Source::read(cuefile)?;
    merge_into(&source, outdir.unwrap_or(&source.dir), basename)?;
    Ok(())
}

/// Writes what `operation` makes of `cuefile` to `outdir` or else the sheet's directory, named
/// `name` or else as the sheet is. Nothing is overwritten.
///
/// # Errors
/// Returns an error if the sheet or its bin files cannot be read, or the new files cannot be
/// written.
pub fn add(
    cuefile: &Path,
    outdir: Option<&Path>,
    name: Option<&str>,
    operation: Operation,
) -> Result<Written> {
    let source = Source::read(cuefile)?;
    let name = match name {
        Some(name) => name,
        None => source.name()?,
    };
    operation.write(&source, outdir.unwrap_or(&source.dir), name)
}

pub enum Replacement {
    /// The numbers of bin files before and after.
    Replaced { old: usize, new: usize },
    /// The sheet's bin files were already as `operation` leaves them.
    Unneeded,
}

/// Replaces `cuefile` and its bin files with what `operation` makes of them, under the sheet's
/// name. The old files are removed only once the new ones hold as many bytes and are in place.
///
/// # Errors
/// Returns an error if the sheet or its bin files cannot be read, or the new files cannot be
/// written or moved into place.
///
/// # Panics
/// Panics if a written bin file has no file name.
pub fn replace(cuefile: &Path, operation: Operation) -> Result<Replacement> {
    let source = Source::read(cuefile)?;
    let unneeded = match operation {
        Operation::Merge => source.bins.len() == 1,
        Operation::Split(_) => source.bins.len() == source.sheet.tracks().len(),
    };
    if unneeded {
        return Ok(Replacement::Unneeded);
    }
    let scratch = tempfile::Builder::new()
        .prefix(SCRATCH_PREFIX)
        .tempdir_in(&source.dir)
        .map_err(|error| Error::Scratch {
            dir: source.dir.clone(),
            source: error,
        })?;
    let written = operation.write(&source, scratch.path(), source.name()?)?;

    let old: BTreeSet<&Path> = source.bins.iter().map(|bin| bin.path.as_path()).collect();
    let old_bytes: u64 = source.bins.iter().map(|bin| bin.size).sum();
    let mut new_bytes = 0;
    let mut new = Vec::with_capacity(written.bins.len());
    for bin in &written.bins {
        new_bytes += fs::metadata(bin)
            .map_err(|error| Error::Read {
                path: bin.clone(),
                source: error,
            })?
            .len();
        let target = source
            .dir
            .join(bin.file_name().expect("a written file has a name"));
        if !old.contains(target.as_path()) && target.exists() {
            return Err(Error::Unlisted {
                target,
                cuefile: source.cuefile.clone(),
            });
        }
        new.push(target);
    }
    if new_bytes != old_bytes {
        return Err(Error::ByteCount {
            cuefile: source.cuefile.clone(),
            new_bytes,
            old_bytes,
        });
    }

    let rename = |from: &Path, to: &Path| {
        fs::rename(from, to).map_err(|error| Error::Move {
            from: from.to_owned(),
            to: to.to_owned(),
            source: error,
        })
    };
    for (bin, target) in written.bins.iter().zip(&new) {
        rename(bin, target)?;
    }
    rename(&written.cue, &source.cuefile)?;
    for path in &old {
        if !new.iter().any(|target| target == path) {
            fs::remove_file(path).map_err(|error| Error::Remove {
                path: path.to_path_buf(),
                source: error,
            })?;
        }
    }
    Ok(Replacement::Replaced {
        old: old.len(),
        new: new.len(),
    })
}

fn merge_into(source: &Source, outdir: &Path, basename: &str) -> Result<Written> {
    let new_cue = new_cue(outdir, basename)?;
    let new_bin = outdir.join(format!("{basename}.{BIN_EXTENSION}"));
    if new_bin.exists() {
        return Err(Error::AlreadyExists { path: new_bin });
    }
    let new_sheet = merged_sheet(&source.sheet, &source.bins, source.sector_size, basename)
        .map_err(|error| Error::Sheet {
            cuefile: source.cuefile.clone(),
            source: Box::new(error),
        })?;
    let mut writer = BufWriter::new(create(&new_bin)?);
    for bin in &source.bins {
        io::copy(&mut open(&bin.path)?, &mut writer).map_err(|error| Error::Write {
            path: new_bin.clone(),
            source: error,
        })?;
    }
    writer.flush().map_err(|error| Error::Write {
        path: new_bin.clone(),
        source: error,
    })?;
    write_sheet(&new_cue, &new_sheet)?;
    Ok(Written {
        bins: vec![new_bin],
        cue: new_cue,
    })
}

/// One bin file per track, named by the Redump convention from `basename`.
fn split_into(source: &Source, outdir: &Path, basename: &str, lead_in: LeadIn) -> Result<Written> {
    let new_cue = new_cue(outdir, basename)?;
    let [bin] = source.bins.as_slice() else {
        return Err(Error::FileCount {
            cuefile: source.cuefile.clone(),
            count: source.bins.len(),
        });
    };
    let tracks = split_tracks(&source.sheet, bin, source.sector_size, basename, lead_in)?;
    let outputs: Vec<PathBuf> = tracks
        .iter()
        .map(|track| outdir.join(&track.filename))
        .collect();
    for output in &outputs {
        if output.exists() {
            return Err(Error::AlreadyExists {
                path: output.clone(),
            });
        }
    }
    let new_sheet = split_sheet(&source.sheet, &tracks).map_err(|error| Error::Sheet {
        cuefile: source.cuefile.clone(),
        source: Box::new(error),
    })?;
    let mut input = BufReader::new(open(&bin.path)?);
    let first = tracks.first().expect("a sheet has a track");
    input
        .seek(SeekFrom::Start(first.start * source.sector_size))
        .map_err(|error| Error::Read {
            path: bin.path.clone(),
            source: error,
        })?;
    for (track, output) in tracks.iter().zip(&outputs) {
        let mut writer = BufWriter::new(create(output)?);
        let copied =
            io::copy(&mut (&mut input).take(track.bytes), &mut writer).map_err(|error| {
                Error::Write {
                    path: output.clone(),
                    source: error,
                }
            })?;
        if copied != track.bytes {
            return Err(Error::EndedEarly {
                path: bin.path.clone(),
                missing: track.bytes - copied,
            });
        }
        writer.flush().map_err(|error| Error::Write {
            path: output.clone(),
            source: error,
        })?;
    }
    write_sheet(&new_cue, &new_sheet)?;
    Ok(Written {
        bins: outputs,
        cue: new_cue,
    })
}

fn open(path: &Path) -> Result<File> {
    File::open(path).map_err(|source| Error::Open {
        path: path.to_owned(),
        source,
    })
}

fn create(path: &Path) -> Result<File> {
    File::create_new(path).map_err(|source| Error::Create {
        path: path.to_owned(),
        source,
    })
}

fn write_sheet(path: &Path, sheet: &CueSheet) -> Result<()> {
    let mut file = create(path)?;
    file.write_all(sheet.to_string().as_bytes())
        .map_err(|source| Error::Write {
            path: path.to_owned(),
            source,
        })?;
    Ok(())
}

struct BinFile {
    path: PathBuf,
    size: u64,
}

/// The files the sheet lists, in `dir`. Every file must be BINARY and exist.
fn bin_files(dir: &Path, sheet: &CueSheet) -> Result<Vec<BinFile>> {
    sheet
        .files()
        .iter()
        .map(|file| {
            if !matches!(file.filetype(), Filetype::Binary) {
                return Err(Error::NotBinary {
                    filename: file.filename().to_owned(),
                    filetype: file.filetype().to_string(),
                });
            }
            let path = dir.join(file.filename());
            let size = fs::metadata(&path)
                .map_err(|source| Error::Read {
                    path: path.clone(),
                    source,
                })?
                .len();
            Ok(BinFile { path, size })
        })
        .collect()
}

/// The sector size the sheet's tracks share.
fn sector_size(sheet: &CueSheet) -> Result<u64> {
    let mut sizes = sheet
        .tracks()
        .iter()
        .map(|track| track.datatype().sector_size());
    let size = sizes.next().expect("a sheet has a track");
    if sizes.any(|other| other != size) {
        return Err(Error::SectorSizes);
    }
    Ok(size)
}

fn sectors(bin: &BinFile, sector_size: u64) -> Result<u64> {
    if !bin.size.is_multiple_of(sector_size) {
        return Err(Error::PartialSector {
            path: bin.path.clone(),
            size: bin.size,
            sector_size,
        });
    }
    Ok(bin.size / sector_size)
}

fn time(frames: u64) -> Result<Time> {
    Time::from_frames(frames).ok_or(Error::PastLastTime { frames })
}

/// The sheet with every file replaced by `<basename>.bin`, each INDEX moved by the sectors of
/// the files before its own.
fn merged_sheet(
    sheet: &CueSheet,
    bins: &[BinFile],
    sector_size: u64,
    basename: &str,
) -> Result<CueSheet> {
    let mut offsets = Vec::with_capacity(bins.len());
    let mut offset = 0;
    for bin in bins {
        offsets.push(offset);
        offset += sectors(bin, sector_size)?;
    }
    let mut commands = Vec::with_capacity(sheet.commands().len());
    let mut tracks = sheet.tracks().iter();
    let mut track = None;
    let mut file_written = false;
    for (command, parameters) in sheet.commands() {
        let parameters: Vec<String> = match command {
            Command::File if file_written => continue,
            Command::File => {
                file_written = true;
                vec![
                    format!("{basename}.{BIN_EXTENSION}"),
                    Filetype::Binary.to_string(),
                ]
            }
            Command::Track => {
                track = tracks.next();
                parameters.iter().map(|p| p.as_str().to_owned()).collect()
            }
            Command::Index => {
                let track = track.expect("an INDEX follows a TRACK");
                let [number, old] = parameters.as_slice() else {
                    unreachable!("an INDEX has two parameters");
                };
                let frames = old
                    .as_str()
                    .parse::<Time>()
                    .expect("a parsed INDEX time")
                    .frames();
                let moved = time(offsets[track.file()] + frames)?;
                vec![number.as_str().to_owned(), moved.to_string()]
            }
            _ => parameters.iter().map(|p| p.as_str().to_owned()).collect(),
        };
        commands.push((*command, parameters));
    }
    Ok(CueSheet::from_commands(&commands)?)
}

struct SplitTrack {
    filename: String,
    /// The sectors from the start of the bin file.
    start: u64,
    bytes: u64,
}

/// Each track's file name and extent in `bin`. A track runs from its first INDEX to the next
/// track's, or to the end of the file. `lead_in` decides what becomes of sectors before the
/// first INDEX of the first track.
fn split_tracks(
    sheet: &CueSheet,
    bin: &BinFile,
    sector_size: u64,
    basename: &str,
    lead_in: LeadIn,
) -> Result<Vec<SplitTrack>> {
    let total = sectors(bin, sector_size)?;
    let mut starts = sheet
        .tracks()
        .iter()
        .map(|track| {
            track
                .indexes()
                .first()
                .map(|index| index.time().frames())
                .ok_or_else(|| Error::NoIndex {
                    track: track.number(),
                })
        })
        .collect::<Result<Vec<_>>>()?;
    if let Some(first) = starts.first_mut()
        && *first > 0
    {
        match lead_in {
            LeadIn::Error => {
                return Err(Error::LeadIn {
                    sector: *first,
                    path: bin.path.clone(),
                });
            }
            LeadIn::FirstTrack => *first = 0,
            LeadIn::Discard => {}
        }
    }
    let count = sheet.tracks().len();
    sheet
        .tracks()
        .iter()
        .enumerate()
        .map(|(position, track)| {
            let start = starts[position];
            let end = starts.get(position + 1).copied().unwrap_or(total);
            if start > end || end > total {
                return Err(Error::TrackPastEnd {
                    track: track.number(),
                    start,
                    path: bin.path.clone(),
                });
            }
            Ok(SplitTrack {
                filename: track_filename(basename, track.number(), count),
                start,
                bytes: (end - start) * sector_size,
            })
        })
        .collect()
}

/// The Redump file name of a track: a lone track is `<basename>.bin`, otherwise
/// `<basename> (Track N).bin`, padding N to two digits past nine tracks.
fn track_filename(basename: &str, number: u8, count: usize) -> String {
    match count {
        1 => format!("{basename}.{BIN_EXTENSION}"),
        2..=9 => format!("{basename} (Track {number}).{BIN_EXTENSION}"),
        _ => format!("{basename} (Track {number:02}).{BIN_EXTENSION}"),
    }
}

/// The sheet with a FILE before every TRACK, each INDEX moved back to the start of its track.
fn split_sheet(sheet: &CueSheet, tracks: &[SplitTrack]) -> Result<CueSheet> {
    let mut commands = Vec::with_capacity(sheet.commands().len() + tracks.len());
    let mut remaining = tracks.iter();
    let mut track = None;
    for (command, parameters) in sheet.commands() {
        let parameters: Vec<String> = match command {
            Command::File => continue,
            Command::Track => {
                let next = remaining.next().expect("a split track per TRACK");
                track = Some(next);
                commands.push((
                    Command::File,
                    vec![next.filename.clone(), Filetype::Binary.to_string()],
                ));
                parameters.iter().map(|p| p.as_str().to_owned()).collect()
            }
            Command::Index => {
                let track = track.expect("an INDEX follows a TRACK");
                let [number, old] = parameters.as_slice() else {
                    unreachable!("an INDEX has two parameters");
                };
                let frames = old
                    .as_str()
                    .parse::<Time>()
                    .expect("a parsed INDEX time")
                    .frames();
                let moved = time(frames - track.start)?;
                vec![number.as_str().to_owned(), moved.to_string()]
            }
            _ => parameters.iter().map(|p| p.as_str().to_owned()).collect(),
        };
        commands.push((*command, parameters));
    }
    Ok(CueSheet::from_commands(&commands)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPLIT: &str = "\
REM COMMENT hi
FILE \"G (Track 1).bin\" BINARY
  TRACK 01 MODE2/2352
    INDEX 01 00:00:00
FILE \"G (Track 2).bin\" BINARY
  TRACK 02 AUDIO
    INDEX 00 00:00:00
    INDEX 01 00:02:00
FILE \"G (Track 3).bin\" BINARY
  TRACK 03 AUDIO
    INDEX 00 00:00:00
    INDEX 01 00:02:00
";

    const MERGED: &str = "\
REM COMMENT hi
FILE \"Merged.bin\" BINARY
  TRACK 01 MODE2/2352
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    INDEX 00 00:01:25
    INDEX 01 00:03:25
  TRACK 03 AUDIO
    INDEX 00 00:04:00
    INDEX 01 00:06:00
";

    fn bins(sectors: &[u64]) -> Vec<BinFile> {
        sectors
            .iter()
            .enumerate()
            .map(|(i, sectors)| BinFile {
                path: PathBuf::from(format!("{i}.bin")),
                size: sectors * 2352,
            })
            .collect()
    }

    #[test]
    fn merge() {
        let sheet = CueSheet::new(SPLIT.as_bytes()).unwrap();
        let merged = merged_sheet(&sheet, &bins(&[100, 200, 300]), 2352, "Merged").unwrap();
        assert_eq!(merged.to_string(), MERGED);
    }

    #[test]
    fn split() {
        let sheet = CueSheet::new(MERGED.as_bytes()).unwrap();
        let tracks = split_tracks(&sheet, &bins(&[600])[0], 2352, "G", LeadIn::Error).unwrap();
        let extents: Vec<(u64, u64)> = tracks.iter().map(|t| (t.start, t.bytes)).collect();
        assert_eq!(
            extents,
            [(0, 100 * 2352), (100, 200 * 2352), (300, 300 * 2352)]
        );
        assert_eq!(split_sheet(&sheet, &tracks).unwrap().to_string(), SPLIT);
    }

    const LEAD_IN: &str = "FILE \"G.bin\" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:02\n  TRACK 02 AUDIO\n    INDEX 01 00:00:05\n";

    #[test]
    fn split_refuses_sectors_before_the_first_track() {
        let sheet = CueSheet::new(LEAD_IN.as_bytes()).unwrap();
        assert!(split_tracks(&sheet, &bins(&[10])[0], 2352, "G", LeadIn::Error).is_err());
    }

    #[test]
    fn split_leaves_out_sectors_before_the_first_track() {
        let sheet = CueSheet::new(LEAD_IN.as_bytes()).unwrap();
        let tracks = split_tracks(&sheet, &bins(&[10])[0], 2352, "G", LeadIn::Discard).unwrap();
        let extents: Vec<(u64, u64)> = tracks.iter().map(|t| (t.start, t.bytes)).collect();
        assert_eq!(extents, [(2, 3 * 2352), (5, 5 * 2352)]);
        assert_eq!(
            split_sheet(&sheet, &tracks).unwrap().to_string(),
            "FILE \"G (Track 1).bin\" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\nFILE \"G (Track 2).bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n"
        );
    }

    #[test]
    fn split_keeps_sectors_before_the_first_track() {
        let sheet = CueSheet::new(LEAD_IN.as_bytes()).unwrap();
        let tracks = split_tracks(&sheet, &bins(&[10])[0], 2352, "G", LeadIn::FirstTrack).unwrap();
        let extents: Vec<(u64, u64)> = tracks.iter().map(|t| (t.start, t.bytes)).collect();
        assert_eq!(extents, [(0, 5 * 2352), (5, 5 * 2352)]);
        assert_eq!(
            split_sheet(&sheet, &tracks).unwrap().to_string(),
            "FILE \"G (Track 1).bin\" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:02\nFILE \"G (Track 2).bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n"
        );
    }

    #[test]
    fn partial_sector() {
        let sheet = CueSheet::new(SPLIT.as_bytes()).unwrap();
        let mut files = bins(&[1, 1, 1]);
        files[1].size += 1;
        assert!(merged_sheet(&sheet, &files, 2352, "Merged").is_err());
    }

    #[test]
    fn track_filenames() {
        assert_eq!(track_filename("G", 1, 1), "G.bin");
        assert_eq!(track_filename("G", 2, 9), "G (Track 2).bin");
        assert_eq!(track_filename("G", 2, 10), "G (Track 02).bin");
    }

    /// A directory holding `G.cue`, a copy of `sheet`, and a bin file of each given name and
    /// sector count, every sector filled with its number in the disc, modulo 256.
    fn disc(sheet: &str, files: &[(&str, u8)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("G.cue"), sheet).unwrap();
        let mut sector = 0_u8;
        for (name, sectors) in files {
            let mut data = Vec::new();
            for _ in 0..*sectors {
                data.extend([sector; 2352]);
                sector = sector.wrapping_add(1);
            }
            fs::write(dir.path().join(name), data).unwrap();
        }
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    const TRACK_FILES: [(&str, u8); 3] = [
        ("G (Track 1).bin", 100),
        ("G (Track 2).bin", 200),
        ("G (Track 3).bin", 50),
    ];

    #[test]
    fn replace_merge_then_split() {
        let dir = disc(SPLIT, &TRACK_FILES);
        let cuefile = dir.path().join("G.cue");
        let tracks: Vec<Vec<u8>> = TRACK_FILES
            .iter()
            .map(|(name, _)| fs::read(dir.path().join(name)).unwrap())
            .collect();

        let merged = replace(&cuefile, Operation::Merge).unwrap();
        assert!(matches!(merged, Replacement::Replaced { old: 3, new: 1 }));
        assert_eq!(names(dir.path()), ["G.bin", "G.cue"]);
        assert_eq!(fs::read(dir.path().join("G.bin")).unwrap(), tracks.concat());
        assert!(matches!(
            replace(&cuefile, Operation::Merge).unwrap(),
            Replacement::Unneeded
        ));

        let split = replace(&cuefile, Operation::Split(LeadIn::Error)).unwrap();
        assert!(matches!(split, Replacement::Replaced { old: 1, new: 3 }));
        assert_eq!(
            names(dir.path()),
            [
                "G (Track 1).bin",
                "G (Track 2).bin",
                "G (Track 3).bin",
                "G.cue"
            ]
        );
        for ((name, _), track) in TRACK_FILES.iter().zip(&tracks) {
            assert_eq!(&fs::read(dir.path().join(name)).unwrap(), track);
        }
        assert_eq!(fs::read_to_string(&cuefile).unwrap(), SPLIT);
        assert!(matches!(
            replace(&cuefile, Operation::Split(LeadIn::Error)).unwrap(),
            Replacement::Unneeded
        ));
    }

    // The merged bin file takes the name of a file the sheet does not list.
    #[test]
    fn replace_keeps_unlisted_file() {
        let dir = disc(SPLIT, &TRACK_FILES);
        fs::write(dir.path().join("G.bin"), "unlisted").unwrap();
        let before = names(dir.path());
        assert!(replace(&dir.path().join("G.cue"), Operation::Merge).is_err());
        assert_eq!(names(dir.path()), before);
        assert_eq!(fs::read_to_string(dir.path().join("G.cue")).unwrap(), SPLIT);
    }

    // The first track starts past the start of the bin file, so leaving the sectors before it
    // out would drop them.
    #[test]
    fn replace_split_keeps_every_byte() {
        let dir = disc(LEAD_IN, &[("G.bin", 10)]);
        let cuefile = dir.path().join("G.cue");
        let before = names(dir.path());
        assert!(replace(&cuefile, Operation::Split(LeadIn::Discard)).is_err());
        assert!(replace(&cuefile, Operation::Split(LeadIn::Error)).is_err());
        assert_eq!(names(dir.path()), before);

        replace(&cuefile, Operation::Split(LeadIn::FirstTrack)).unwrap();
        let track = fs::read(dir.path().join("G (Track 1).bin")).unwrap();
        assert_eq!(track.len(), 5 * 2352);
        assert_eq!((track[0], track[5 * 2352 - 1]), (0, 4));
    }
}
