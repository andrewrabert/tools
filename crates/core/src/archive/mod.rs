pub mod detect;
pub mod listing;
pub mod password;
pub mod process;
pub mod reader;
pub mod temp;
pub mod tree;

use std::fmt;
use std::io;
use std::num::{ParseFloatError, ParseIntError};
use std::path::{PathBuf, StripPrefixError};
use std::process::ExitStatus;
use std::str::Utf8Error;
use std::string::FromUtf8Error;

use zip::result::ZipError;

use crate::cue::{self, CueSheetError};

#[derive(Clone, Copy)]
pub enum Overwrite {
    Keep,
    Replace,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    NotInstalled {
        program: String,
    },
    SevenZipNotInstalled,
    NotGnuTar,
    Spawn {
        command: String,
        source: io::Error,
    },
    Wait {
        command: String,
        source: io::Error,
    },
    Feed {
        command: String,
        source: io::Error,
    },
    NoStdin {
        command: String,
    },
    Failed {
        command: String,
        status: ExitStatus,
    },
    FailedWith {
        command: String,
        status: ExitStatus,
        detail: String,
    },
    Open {
        path: PathBuf,
        source: io::Error,
    },
    Read {
        path: PathBuf,
        source: io::Error,
    },
    List {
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
    SetMode {
        path: PathBuf,
        source: io::Error,
    },
    Move {
        target: PathBuf,
        source: io::Error,
    },
    Copy {
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
    TempDirIn {
        parent: PathBuf,
        source: io::Error,
    },
    TempFileIn {
        parent: PathBuf,
        source: io::Error,
    },
    TempDir(io::Error),
    DuplicateOutput(io::Error),
    WriteStdout(io::Error),
    StdoutUnsupported,
    MembersUnsupported,
    OverwriteUnsupported,
    PasswordUnsupported,
    CueSheetPassword,
    NoFileName {
        path: PathBuf,
    },
    NoParent {
        path: PathBuf,
    },
    NotUtf8 {
        path: PathBuf,
    },
    AlreadyExists {
        path: PathBuf,
    },
    Unsupported {
        path: PathBuf,
    },
    UnsupportedTrack {
        datatype: String,
    },
    ParseCueSheet {
        path: PathBuf,
        source: CueSheetError,
    },
    MissingDataFile {
        path: PathBuf,
    },
    NotCueSheet {
        path: PathBuf,
    },
    Merge(cue::bin::Error),
    Tracks(cue::extract::Error),
    ScriptLength,
    SetupArchiveSize,
    LocateGameData {
        installer: PathBuf,
        source: Box<Self>,
    },
    Zip {
        path: PathBuf,
        source: ZipError,
    },
    InnoextractChecksum {
        line: String,
    },
    NotIncluded {
        member: String,
    },
    OneMemberToStdout,
    NszNoOutput,
    SevenZipSize {
        value: String,
    },
    SevenZipModifiedEncoding(Utf8Error),
    SevenZipModifiedTime {
        value: String,
        source: jiff::Error,
    },
    SevenZipModifiedFraction {
        value: String,
        source: ParseIntError,
    },
    SevenZipModifiedTimestamp {
        value: String,
        source: ParseFloatError,
    },
    SevenZipOutput {
        line: String,
    },
    SevenZipVolumeCount {
        count: String,
        source: ParseIntError,
    },
    SevenZipVolumes {
        name: String,
    },
    MissingVolume {
        path: PathBuf,
    },
    UdisksInfoEncoding(FromUtf8Error),
    UdisksInfo,
    Udisksctl {
        output: String,
    },
    NotRoot,
    HoldsFilesystem {
        device: String,
    },
    NoPartitionTable {
        device: String,
    },
    Partition {
        partition: String,
    },
    FilesystemCount {
        device: String,
    },
    NotUnderMount(StripPrefixError),
    UnaceOutput,
    LsarOutput(serde_json::Error),
    LsarNoContents,
    LsarDuplicate {
        name: String,
    },
    LsarNoVolumes,
    UnrarName(FromUtf8Error),
    EntryName(FromUtf8Error),
    RenderListing(serde_json::Error),
}

impl fmt::Display for Error {
    #[expect(clippy::too_many_lines, reason = "one arm per message")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(source) => fmt::Display::fmt(source, f),
            Self::NotInstalled { program } => write!(f, "{program} is not installed"),
            Self::SevenZipNotInstalled => f.write_str("neither 7zz nor 7z is installed"),
            Self::NotGnuTar => f.write_str("tar is not GNU tar"),
            Self::Spawn { command, .. } => write!(f, "running {command}"),
            Self::Wait { command, .. } => write!(f, "waiting for {command}"),
            Self::Feed { command, .. } => write!(f, "writing to {command}"),
            Self::NoStdin { command } => write!(f, "{command} has no stdin"),
            Self::Failed { command, status } => write!(f, "{command} failed: {status}"),
            Self::FailedWith {
                command,
                status,
                detail,
            } => write!(f, "{command} failed: {status}: {detail}"),
            Self::Open { path, .. } => write!(f, "opening {}", path.display()),
            Self::Read { path, .. } | Self::Zip { path, .. } => {
                write!(f, "reading {}", path.display())
            }
            Self::List { path, .. } => write!(f, "listing {}", path.display()),
            Self::Create { path, .. } => write!(f, "creating {}", path.display()),
            Self::Write { path, .. } => write!(f, "writing {}", path.display()),
            Self::Remove { path, .. } => write!(f, "removing {}", path.display()),
            Self::SetMode { path, .. } => write!(f, "setting the mode of {}", path.display()),
            Self::Move { target, .. } => write!(f, "moving to {}", target.display()),
            Self::Copy { from, to, .. } => {
                write!(f, "copying {} to {}", from.display(), to.display())
            }
            Self::TempDirIn { parent, .. } => {
                write!(f, "creating a temporary directory in {}", parent.display())
            }
            Self::TempFileIn { parent, .. } => {
                write!(f, "creating a temporary file in {}", parent.display())
            }
            Self::TempDir(_) => f.write_str("creating a temporary directory"),
            Self::DuplicateOutput(_) => f.write_str("duplicating the output stream"),
            Self::WriteStdout(_) => f.write_str("writing to stdout"),
            Self::StdoutUnsupported => {
                f.write_str("this archive type cannot be extracted to stdout")
            }
            Self::MembersUnsupported => {
                f.write_str("this archive type cannot extract single members")
            }
            Self::OverwriteUnsupported => {
                f.write_str("this archive type cannot overwrite existing files")
            }
            Self::PasswordUnsupported => f.write_str("this archive type cannot take a password"),
            Self::CueSheetPassword => f.write_str("cue sheets cannot take a password"),
            Self::NoFileName { path } => write!(f, "{} has no file name", path.display()),
            Self::NoParent { path } => write!(f, "{} has no parent", path.display()),
            Self::NotUtf8 { path } => write!(f, "{} is not valid UTF-8", path.display()),
            Self::AlreadyExists { path } => write!(f, "{} already exists", path.display()),
            Self::Unsupported { path } => {
                write!(f, "{} is not a supported archive", path.display())
            }
            Self::UnsupportedTrack { datatype } => write!(f, "unsupported track type {datatype}"),
            Self::ParseCueSheet { path, .. } => write!(f, "parsing {}", path.display()),
            Self::MissingDataFile { path } => write!(
                f,
                "{} named in the cue sheet does not exist",
                path.display()
            ),
            Self::NotCueSheet { path } => {
                write!(f, "{} must end with .{}", path.display(), cue::EXTENSION)
            }
            Self::Merge(source) => fmt::Display::fmt(source, f),
            Self::Tracks(source) => fmt::Display::fmt(source, f),
            Self::ScriptLength => f.write_str("the script does not say how long it is"),
            Self::SetupArchiveSize => {
                f.write_str("the script does not give the size of the MojoSetup archive")
            }
            Self::LocateGameData { installer, .. } => {
                write!(f, "locating the game data in {}", installer.display())
            }
            Self::InnoextractChecksum { line } => {
                write!(f, "unexpected innoextract checksum: {line}")
            }
            Self::NotIncluded { member } => write!(f, "{member} is not included in the archive"),
            Self::OneMemberToStdout => {
                f.write_str("exactly one path must be specified when extracting to stdout")
            }
            Self::NszNoOutput => f.write_str("nsz produced no file"),
            Self::SevenZipSize { value } => write!(f, "unexpected 7z size: {value}"),
            Self::SevenZipModifiedEncoding(_) => f.write_str("unexpected 7z modification time"),
            Self::SevenZipModifiedTime { value, .. }
            | Self::SevenZipModifiedFraction { value, .. }
            | Self::SevenZipModifiedTimestamp { value, .. } => {
                write!(f, "unexpected 7z modification time: {value}")
            }
            Self::SevenZipOutput { line } => write!(f, "unexpected 7z output: {line}"),
            Self::SevenZipVolumeCount { count, .. } => {
                write!(f, "unexpected 7z volume count: {count}")
            }
            Self::SevenZipVolumes { name } => write!(f, "cannot tell the volumes of {name}"),
            Self::MissingVolume { path } => write!(f, "missing volume {}", path.display()),
            Self::UdisksInfoEncoding(_) => f.write_str("udisksctl info is not valid UTF-8"),
            Self::UdisksInfo => f.write_str("unexpected udisksctl info output"),
            Self::Udisksctl { output } => write!(f, "udisksctl error: {output}"),
            Self::NotRoot => f.write_str("must be extracted as root"),
            Self::HoldsFilesystem { device } => write!(
                f,
                "{device} holds a filesystem rather than a partition table"
            ),
            Self::NoPartitionTable { device } => write!(f, "{device} has no partition table"),
            Self::Partition { partition } => write!(f, "unexpected partition {partition}"),
            Self::FilesystemCount { device } => {
                write!(f, "{device} does not hold exactly one filesystem")
            }
            Self::NotUnderMount(source) => fmt::Display::fmt(source, f),
            Self::UnaceOutput => f.write_str("unable to parse unace output"),
            Self::LsarOutput(_) => f.write_str("parsing the output of lsar"),
            Self::LsarNoContents => f.write_str("lsar reported no contents"),
            Self::LsarDuplicate { name } => write!(f, "lsar listed {name} twice"),
            Self::LsarNoVolumes => f.write_str("lsar reported no volumes"),
            Self::UnrarName(_) => f.write_str("unrar listed a name that is not UTF-8"),
            Self::EntryName(_) => f.write_str("an entry name is not valid UTF-8"),
            Self::RenderListing(_) => f.write_str("rendering the listing"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(source) => std::error::Error::source(source),
            Self::NotInstalled { .. }
            | Self::SevenZipNotInstalled
            | Self::NotGnuTar
            | Self::NoStdin { .. }
            | Self::Failed { .. }
            | Self::FailedWith { .. }
            | Self::StdoutUnsupported
            | Self::MembersUnsupported
            | Self::OverwriteUnsupported
            | Self::PasswordUnsupported
            | Self::CueSheetPassword
            | Self::NoFileName { .. }
            | Self::NoParent { .. }
            | Self::NotUtf8 { .. }
            | Self::AlreadyExists { .. }
            | Self::Unsupported { .. }
            | Self::UnsupportedTrack { .. }
            | Self::MissingDataFile { .. }
            | Self::NotCueSheet { .. }
            | Self::ScriptLength
            | Self::SetupArchiveSize
            | Self::InnoextractChecksum { .. }
            | Self::NotIncluded { .. }
            | Self::OneMemberToStdout
            | Self::NszNoOutput
            | Self::SevenZipSize { .. }
            | Self::SevenZipOutput { .. }
            | Self::SevenZipVolumes { .. }
            | Self::MissingVolume { .. }
            | Self::UdisksInfo
            | Self::Udisksctl { .. }
            | Self::NotRoot
            | Self::HoldsFilesystem { .. }
            | Self::NoPartitionTable { .. }
            | Self::Partition { .. }
            | Self::FilesystemCount { .. }
            | Self::UnaceOutput
            | Self::LsarNoContents
            | Self::LsarDuplicate { .. }
            | Self::LsarNoVolumes => None,
            Self::Spawn { source, .. }
            | Self::Wait { source, .. }
            | Self::Feed { source, .. }
            | Self::Open { source, .. }
            | Self::Read { source, .. }
            | Self::List { source, .. }
            | Self::Create { source, .. }
            | Self::Write { source, .. }
            | Self::Remove { source, .. }
            | Self::SetMode { source, .. }
            | Self::Move { source, .. }
            | Self::Copy { source, .. }
            | Self::TempDirIn { source, .. }
            | Self::TempFileIn { source, .. }
            | Self::TempDir(source)
            | Self::DuplicateOutput(source)
            | Self::WriteStdout(source) => Some(source),
            Self::ParseCueSheet { source, .. } => Some(source),
            Self::Merge(source) => std::error::Error::source(source),
            Self::Tracks(source) => std::error::Error::source(source),
            Self::LocateGameData { source, .. } => Some(source.as_ref()),
            Self::Zip { source, .. } => Some(source),
            Self::SevenZipModifiedEncoding(source) => Some(source),
            Self::SevenZipModifiedTime { source, .. } => Some(source),
            Self::SevenZipModifiedFraction { source, .. }
            | Self::SevenZipVolumeCount { source, .. } => Some(source),
            Self::SevenZipModifiedTimestamp { source, .. } => Some(source),
            Self::UdisksInfoEncoding(source)
            | Self::UnrarName(source)
            | Self::EntryName(source) => Some(source),
            Self::NotUnderMount(source) => std::error::Error::source(source),
            Self::LsarOutput(source) | Self::RenderListing(source) => Some(source),
        }
    }
}

impl From<cue::bin::Error> for Error {
    fn from(source: cue::bin::Error) -> Self {
        Self::Merge(source)
    }
}

impl From<cue::extract::Error> for Error {
    fn from(source: cue::extract::Error) -> Self {
        Self::Tracks(source)
    }
}
