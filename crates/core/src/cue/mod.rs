pub mod bin;
pub mod extract;
pub mod split;

use std::ffi::OsStr;
use std::fmt;
use std::path::Path;

use winnow::Parser;

use crate::chardet::{self, MalformedError};
use winnow::combinator::{alt, preceded, repeat};
use winnow::error::{EmptyError, ParseError};
use winnow::stream::Stream;
use winnow::token::{take_till, take_while};

pub const EXTENSION: &str = "cue";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Catalog,
    Cdtextfile,
    File,
    Flags,
    Index,
    Isrc,
    Performer,
    Postgap,
    Pregap,
    Rem,
    Songwriter,
    Title,
    Track,
}

impl TryFrom<&str> for Command {
    type Error = CueSheetError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        match text {
            "CATALOG" => Ok(Self::Catalog),
            "CDTEXTFILE" => Ok(Self::Cdtextfile),
            "FILE" => Ok(Self::File),
            "FLAGS" => Ok(Self::Flags),
            "INDEX" => Ok(Self::Index),
            "ISRC" => Ok(Self::Isrc),
            "PERFORMER" => Ok(Self::Performer),
            "POSTGAP" => Ok(Self::Postgap),
            "PREGAP" => Ok(Self::Pregap),
            "REM" => Ok(Self::Rem),
            "SONGWRITER" => Ok(Self::Songwriter),
            "TITLE" => Ok(Self::Title),
            "TRACK" => Ok(Self::Track),
            other => Err(CueSheetError::UnknownCommand(other.to_owned())),
        }
    }
}

impl Command {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Catalog => "CATALOG",
            Self::Cdtextfile => "CDTEXTFILE",
            Self::File => "FILE",
            Self::Flags => "FLAGS",
            Self::Index => "INDEX",
            Self::Isrc => "ISRC",
            Self::Performer => "PERFORMER",
            Self::Postgap => "POSTGAP",
            Self::Pregap => "PREGAP",
            Self::Rem => "REM",
            Self::Songwriter => "SONGWRITER",
            Self::Title => "TITLE",
            Self::Track => "TRACK",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Parameter(String);

impl Parameter {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Parameter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() || self.0.contains(|c: char| c.is_whitespace() || c == '"') {
            write!(f, "\"{}\"", self.0)
        } else {
            f.write_str(&self.0)
        }
    }
}

pub struct CueSheet {
    commands: Vec<(Command, Vec<Parameter>)>,
    files: Vec<File>,
    tracks: Vec<Track>,
}

impl CueSheet {
    /// # Errors
    /// Returns an error if `data` is not a valid cue sheet in UTF-8.
    pub fn new(data: &[u8]) -> Result<Self, CueSheetError> {
        let text = chardet::to_utf8(data).map_err(CueSheetError::MalformedEncoding)?;
        if text.as_bytes() != data {
            return Err(CueSheetError::CharacterEncoding(text.into_owned()));
        }
        let mut lines = Vec::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let (name, parameters): (&str, Vec<&str>) =
                (word, repeat(0.., preceded(whitespace, argument)))
                    .parse(line)
                    .map_err(|_: ParseError<&str, EmptyError>| CueSheetError::UnmatchedQuote)?;
            lines.push((Command::try_from(name)?, parameters, raw));
        }
        Self::build(lines)
    }

    /// A sheet of `commands` and their parameters, validated like the lines of a sheet.
    ///
    /// # Errors
    /// Returns an error if `commands` do not make a valid cue sheet.
    pub fn from_commands(commands: &[(Command, Vec<String>)]) -> Result<Self, CueSheetError> {
        let raws: Vec<String> = commands
            .iter()
            .map(|(command, parameters)| {
                let mut raw = command.as_str().to_owned();
                for parameter in parameters {
                    raw.push(' ');
                    raw.push_str(&Parameter(parameter.clone()).to_string());
                }
                raw
            })
            .collect();
        let lines = commands
            .iter()
            .zip(&raws)
            .map(|((command, parameters), raw)| {
                let parameters: Vec<&str> = parameters.iter().map(String::as_str).collect();
                (*command, parameters, raw.as_str())
            })
            .collect();
        Self::build(lines)
    }

    fn build(lines: Vec<(Command, Vec<&str>, &str)>) -> Result<Self, CueSheetError> {
        let mut commands = Vec::new();
        let mut files: Vec<File> = Vec::new();
        let mut tracks: Vec<Track> = Vec::new();
        for (command, parameters, raw) in lines {
            let parameters: Vec<Parameter> = match command {
                Command::File => {
                    let file: File = parse(&parameters, raw)?;
                    let parameters = file.tokens().map(Parameter).into();
                    files.push(file);
                    parameters
                }
                Command::Track => {
                    if files.is_empty() {
                        return Err(CueSheetError::TrackOutsideFile(raw.to_owned()));
                    }
                    let mut track: Track = parse(&parameters, raw)?;
                    track.file = files.len() - 1;
                    let parameters = track.tokens().map(Parameter).into();
                    tracks.push(track);
                    parameters
                }
                Command::Index => {
                    let Some(track) = tracks.last_mut() else {
                        return Err(CueSheetError::IndexOutsideTrack(raw.to_owned()));
                    };
                    let index: Index = parse(&parameters, raw)?;
                    let parameters = index.tokens().map(Parameter).into();
                    track.indexes.push(index);
                    parameters
                }
                Command::Rem if parameters.first() == Some(&"SESSION") => {
                    let session: Session = parse(&parameters, raw)?;
                    session.tokens().map(Parameter).into()
                }
                Command::Rem
                | Command::Catalog
                | Command::Cdtextfile
                | Command::Flags
                | Command::Isrc
                | Command::Performer
                | Command::Postgap
                | Command::Pregap
                | Command::Songwriter
                | Command::Title => parameters
                    .into_iter()
                    .map(|parameter| Parameter(parameter.to_owned()))
                    .collect(),
            };
            commands.push((command, parameters));
        }
        if tracks.is_empty() {
            return Err(CueSheetError::NoTracks);
        }
        Ok(Self {
            commands,
            files,
            tracks,
        })
    }

    #[must_use]
    pub fn commands(&self) -> &[(Command, Vec<Parameter>)] {
        &self.commands
    }

    #[must_use]
    pub fn files(&self) -> &[File] {
        &self.files
    }

    #[must_use]
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }
}

/// The sheet's lines, indented, one space between tokens, each line ending in `\n`. `FILE` is
/// indented 0 and `TRACK` 2. Any other command is 0 before the first `TRACK` and 4 after it.
/// `REM` takes the indent of the next line that is not `REM`, or 0 at the end of the sheet.
/// The file name of `FILE` and `CDTEXTFILE` and the text of `PERFORMER`, `SONGWRITER` and `TITLE`
/// are always quoted, as many cue sheet readers expect.
impl fmt::Display for CueSheet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut in_track = false;
        let mut indents: Vec<Option<usize>> = self
            .commands
            .iter()
            .map(|(command, _)| match command {
                Command::File => Some(0),
                Command::Track => {
                    in_track = true;
                    Some(2)
                }
                Command::Rem => None,
                Command::Catalog
                | Command::Cdtextfile
                | Command::Flags
                | Command::Index
                | Command::Isrc
                | Command::Performer
                | Command::Postgap
                | Command::Pregap
                | Command::Songwriter
                | Command::Title => Some(if in_track { 4 } else { 0 }),
            })
            .collect();
        let mut next = 0;
        for indent in indents.iter_mut().rev() {
            next = *indent.get_or_insert(next);
        }
        for ((command, parameters), indent) in
            self.commands.iter().zip(indents.into_iter().flatten())
        {
            write!(f, "{:indent$}{}", "", command.as_str())?;
            let mut parameters = parameters.iter();
            match command {
                Command::Cdtextfile
                | Command::File
                | Command::Performer
                | Command::Songwriter
                | Command::Title => {
                    if let Some(text) = parameters.next() {
                        write!(f, " \"{}\"", text.as_str())?;
                    }
                }
                Command::Catalog
                | Command::Flags
                | Command::Index
                | Command::Isrc
                | Command::Postgap
                | Command::Pregap
                | Command::Rem
                | Command::Track => {}
            }
            for parameter in parameters {
                write!(f, " {parameter}")?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}

fn word<'i>(input: &mut &'i str) -> winnow::Result<&'i str, EmptyError> {
    take_till(1.., char::is_whitespace).parse_next(input)
}

fn whitespace<'i>(input: &mut &'i str) -> winnow::Result<&'i str, EmptyError> {
    take_while(0.., char::is_whitespace).parse_next(input)
}

fn argument<'i>(input: &mut &'i str) -> winnow::Result<&'i str, EmptyError> {
    alt((quoted, bare)).parse_next(input)
}

fn quoted<'i>(input: &mut &'i str) -> winnow::Result<&'i str, EmptyError> {
    '"'.parse_next(input)?;
    let end = input.rfind('"').ok_or(EmptyError)?;
    let value = input.next_slice(end);
    '"'.parse_next(input)?;
    Ok(value)
}

fn bare<'i>(input: &mut &'i str) -> winnow::Result<&'i str, EmptyError> {
    take_till(1.., |c: char| c.is_whitespace() || c == '"').parse_next(input)
}

trait Tokens<const N: usize>: Sized {
    fn from_tokens(tokens: [&str; N]) -> Result<Self, CueSheetError>;
    fn tokens(&self) -> [String; N];
}

fn parse<T: Tokens<N>, const N: usize>(parameters: &[&str], raw: &str) -> Result<T, CueSheetError> {
    let tokens: [&str; N] = parameters
        .try_into()
        .map_err(|_| CueSheetError::ParseCommand(raw.to_owned()))?;
    T::from_tokens(tokens)
}

pub struct File {
    filename: String,
    filetype: Filetype,
}

impl File {
    #[must_use]
    pub fn filename(&self) -> &str {
        &self.filename
    }

    #[must_use]
    pub const fn filetype(&self) -> &Filetype {
        &self.filetype
    }
}

impl Tokens<2> for File {
    fn from_tokens([filename, filetype]: [&str; 2]) -> Result<Self, CueSheetError> {
        if Path::new(filename).file_name() != Some(OsStr::new(filename)) {
            return Err(CueSheetError::Filename(filename.to_owned()));
        }
        Ok(Self {
            filename: filename.to_owned(),
            filetype: Filetype::from(filetype),
        })
    }

    fn tokens(&self) -> [String; 2] {
        [self.filename.clone(), self.filetype.to_string()]
    }
}

pub enum Filetype {
    Binary,
    Motorola,
    Aiff,
    Wave,
    Mp3,
    Other(String),
}

impl From<&str> for Filetype {
    fn from(text: &str) -> Self {
        match text {
            "BINARY" => Self::Binary,
            "MOTOROLA" => Self::Motorola,
            "AIFF" => Self::Aiff,
            "WAVE" => Self::Wave,
            "MP3" => Self::Mp3,
            other => Self::Other(other.to_owned()),
        }
    }
}

impl fmt::Display for Filetype {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Binary => "BINARY",
            Self::Motorola => "MOTOROLA",
            Self::Aiff => "AIFF",
            Self::Wave => "WAVE",
            Self::Mp3 => "MP3",
            Self::Other(text) => text,
        })
    }
}

pub struct Track {
    number: TrackNumber,
    datatype: Datatype,
    indexes: Vec<Index>,
    /// The position in the sheet's files of the file the track is in.
    file: usize,
}

struct TrackNumber(u8);

impl TryFrom<&str> for TrackNumber {
    type Error = CueSheetError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        match text.parse() {
            Ok(number @ 1..=99) => Ok(Self(number)),
            _ => Err(CueSheetError::TrackNumber(text.to_owned())),
        }
    }
}

impl fmt::Display for TrackNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}", self.0)
    }
}

struct SessionNumber(u8);

impl TryFrom<&str> for SessionNumber {
    type Error = CueSheetError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        match text.parse() {
            Ok(number @ 1..=99) => Ok(Self(number)),
            _ => Err(CueSheetError::SessionNumber(text.to_owned())),
        }
    }
}

impl fmt::Display for SessionNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}", self.0)
    }
}

struct Session {
    number: SessionNumber,
}

impl Tokens<2> for Session {
    fn from_tokens([_, number]: [&str; 2]) -> Result<Self, CueSheetError> {
        Ok(Self {
            number: SessionNumber::try_from(number)?,
        })
    }

    fn tokens(&self) -> [String; 2] {
        ["SESSION".to_owned(), self.number.to_string()]
    }
}

impl Track {
    #[must_use]
    pub const fn number(&self) -> u8 {
        self.number.0
    }

    #[must_use]
    pub const fn datatype(&self) -> &Datatype {
        &self.datatype
    }

    #[must_use]
    pub fn indexes(&self) -> &[Index] {
        &self.indexes
    }

    /// The position in the sheet's files of the file the track is in.
    #[must_use]
    pub const fn file(&self) -> usize {
        self.file
    }
}

impl Tokens<2> for Track {
    fn from_tokens([number, datatype]: [&str; 2]) -> Result<Self, CueSheetError> {
        Ok(Self {
            number: TrackNumber::try_from(number)?,
            datatype: Datatype::try_from(datatype)?,
            indexes: Vec::new(),
            file: 0,
        })
    }

    fn tokens(&self) -> [String; 2] {
        [self.number.to_string(), self.datatype.to_string()]
    }
}

pub struct Index {
    number: IndexNumber,
    time: Time,
}

impl Index {
    #[must_use]
    pub const fn number(&self) -> u8 {
        self.number.0
    }

    #[must_use]
    pub const fn time(&self) -> Time {
        self.time
    }
}

impl Tokens<2> for Index {
    fn from_tokens([number, time]: [&str; 2]) -> Result<Self, CueSheetError> {
        Ok(Self {
            number: IndexNumber::try_from(number)?,
            time: Time::try_from(time)?,
        })
    }

    fn tokens(&self) -> [String; 2] {
        [self.number.to_string(), self.time.to_string()]
    }
}

struct IndexNumber(u8);

impl TryFrom<&str> for IndexNumber {
    type Error = CueSheetError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        two_digits
            .parse(text)
            .map(IndexNumber)
            .map_err(|_: ParseError<&str, EmptyError>| CueSheetError::IndexNumber(text.to_owned()))
    }
}

impl fmt::Display for IndexNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}", self.0)
    }
}

/// A position on the disc in minutes, seconds, and frames, at 75 frames a second.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Time {
    minutes: u8,
    seconds: u8,
    frames: u8,
}

impl Time {
    pub const FRAMES_PER_SECOND: u64 = 75;
    const FRAMES_PER_MINUTE: u64 = 60 * Self::FRAMES_PER_SECOND;

    /// The time `frames` frames into the disc, or `None` past 99:59:74.
    #[must_use]
    pub fn from_frames(frames: u64) -> Option<Self> {
        let minutes = u8::try_from(frames / Self::FRAMES_PER_MINUTE).ok()?;
        if minutes > 99 {
            return None;
        }
        let rest = frames % Self::FRAMES_PER_MINUTE;
        Some(Self {
            minutes,
            seconds: (rest / Self::FRAMES_PER_SECOND) as u8,
            frames: (rest % Self::FRAMES_PER_SECOND) as u8,
        })
    }

    /// The frames from the start of the disc.
    #[must_use]
    pub fn frames(self) -> u64 {
        u64::from(self.minutes) * Self::FRAMES_PER_MINUTE
            + u64::from(self.seconds) * Self::FRAMES_PER_SECOND
            + u64::from(self.frames)
    }
}

impl TryFrom<&str> for Time {
    type Error = CueSheetError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        let (minutes, seconds, frames) = (
            two_digits,
            preceded(':', two_digits.verify(|seconds: &u8| *seconds <= 59)),
            preceded(':', two_digits.verify(|frames: &u8| *frames <= 74)),
        )
            .parse(text)
            .map_err(|_: ParseError<&str, EmptyError>| CueSheetError::Time(text.to_owned()))?;
        Ok(Self {
            minutes,
            seconds,
            frames,
        })
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02}:{:02}:{:02}",
            self.minutes, self.seconds, self.frames
        )
    }
}

fn two_digits(input: &mut &str) -> winnow::Result<u8, EmptyError> {
    take_while(2, |c: char| c.is_ascii_digit())
        .parse_to()
        .parse_next(input)
}

pub enum Datatype {
    Audio,
    Cdg,
    Mode1_2048,
    Mode1_2352,
    Mode2_2336,
    Mode2_2352,
    Cdi2336,
    Cdi2352,
}

impl Datatype {
    /// The bytes of a sector in a file of this datatype.
    #[must_use]
    pub const fn sector_size(&self) -> u64 {
        match self {
            Self::Audio | Self::Mode1_2352 | Self::Mode2_2352 | Self::Cdi2352 => 2352,
            Self::Cdg => 2448,
            Self::Mode1_2048 => 2048,
            Self::Mode2_2336 | Self::Cdi2336 => 2336,
        }
    }
}

impl TryFrom<&str> for Datatype {
    type Error = CueSheetError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        match text {
            "AUDIO" => Ok(Self::Audio),
            "CDG" => Ok(Self::Cdg),
            "MODE1/2048" => Ok(Self::Mode1_2048),
            "MODE1/2352" => Ok(Self::Mode1_2352),
            "MODE2/2336" => Ok(Self::Mode2_2336),
            "MODE2/2352" => Ok(Self::Mode2_2352),
            "CDI/2336" => Ok(Self::Cdi2336),
            "CDI/2352" => Ok(Self::Cdi2352),
            other => Err(CueSheetError::Datatype(other.to_owned())),
        }
    }
}

impl fmt::Display for Datatype {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Audio => "AUDIO",
            Self::Cdg => "CDG",
            Self::Mode1_2048 => "MODE1/2048",
            Self::Mode1_2352 => "MODE1/2352",
            Self::Mode2_2336 => "MODE2/2336",
            Self::Mode2_2352 => "MODE2/2352",
            Self::Cdi2336 => "CDI/2336",
            Self::Cdi2352 => "CDI/2352",
        })
    }
}

#[derive(Debug)]
pub enum CueSheetError {
    CharacterEncoding(String),
    MalformedEncoding(MalformedError),
    NoTracks,
    UnknownCommand(String),
    UnmatchedQuote,
    ParseCommand(String),
    TrackNumber(String),
    SessionNumber(String),
    Datatype(String),
    IndexNumber(String),
    Time(String),
    IndexOutsideTrack(String),
    TrackOutsideFile(String),
    Filename(String),
}

impl fmt::Display for CueSheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CharacterEncoding(_) => {
                f.write_str("the cue sheet is not UTF-8 without a byte-order mark")
            }
            Self::MalformedEncoding(source) => fmt::Display::fmt(source, f),
            Self::NoTracks => f.write_str("the cue sheet has no tracks"),
            Self::UnknownCommand(value) => write!(f, "{value:?} is not a command"),
            Self::UnmatchedQuote => f.write_str("a quotation mark has no partner"),
            Self::ParseCommand(value) => write!(f, "{value:?}"),
            Self::TrackNumber(value) => write!(f, "{value:?} is not a track number from 1 to 99"),
            Self::SessionNumber(value) => {
                write!(f, "{value:?} is not a session number from 1 to 99")
            }
            Self::Datatype(value) => write!(f, "{value:?} is not a track datatype"),
            Self::IndexNumber(value) => write!(f, "{value:?} is not an index number from 00 to 99"),
            Self::Time(value) => write!(
                f,
                "{value:?} is not a time mm:ss:ff with seconds up to 59 and frames up to 74"
            ),
            Self::IndexOutsideTrack(value) => write!(f, "{value:?} comes before any TRACK"),
            Self::TrackOutsideFile(value) => write!(f, "{value:?} comes before any FILE"),
            Self::Filename(value) => {
                write!(f, "{value:?} must name a file in the cue sheet's directory")
            }
        }
    }
}

impl std::error::Error for CueSheetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CharacterEncoding(_)
            | Self::NoTracks
            | Self::UnknownCommand(_)
            | Self::UnmatchedQuote
            | Self::ParseCommand(_)
            | Self::TrackNumber(_)
            | Self::SessionNumber(_)
            | Self::Datatype(_)
            | Self::IndexNumber(_)
            | Self::Time(_)
            | Self::IndexOutsideTrack(_)
            | Self::TrackOutsideFile(_)
            | Self::Filename(_) => None,
            Self::MalformedEncoding(source) => std::error::Error::source(source),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Hand-written cue sheets. Each invalid one is a minimal sheet with a single defect.
    macro_rules! fixture {
        ($name:literal) => {
            include_bytes!(concat!("testdata/", $name, ".cue"))
        };
    }

    fn sheet(data: &[u8]) -> CueSheet {
        CueSheet::new(data).expect("valid cue sheet")
    }

    fn formatted(data: &[u8]) -> String {
        sheet(data).to_string()
    }

    fn text(data: &'static [u8]) -> &'static str {
        std::str::from_utf8(data).expect("UTF-8 fixture")
    }

    fn canonical_text() -> &'static str {
        text(fixture!("canonical"))
    }

    fn error(data: &[u8]) -> CueSheetError {
        CueSheet::new(data).err().expect("invalid cue sheet")
    }

    #[test]
    fn canonical() {
        let sheet = sheet(fixture!("canonical"));
        assert_eq!(sheet.to_string(), canonical_text());

        let numbers: Vec<u8> = sheet.tracks.iter().map(|track| track.number.0).collect();
        assert_eq!(numbers, [1, 2]);
        assert!(
            sheet
                .tracks
                .iter()
                .all(|track| matches!(track.datatype, Datatype::Audio))
        );

        let indexes = &sheet.tracks[1].indexes;
        assert_eq!(indexes.len(), 2);
        assert_eq!(indexes[0].number.0, 0);
        assert_eq!(
            (
                indexes[0].time.minutes,
                indexes[0].time.seconds,
                indexes[0].time.frames
            ),
            (3, 58, 70)
        );
        assert_eq!(indexes[1].number.0, 1);
        assert_eq!(
            (
                indexes[1].time.minutes,
                indexes[1].time.seconds,
                indexes[1].time.frames
            ),
            (4, 0, 0)
        );
    }

    // canonical with bad indentation, extra spaces, a blank line, unpadded track numbers, a
    // needlessly quoted token, and an unquoted title.
    #[test]
    fn unformatted() {
        assert_eq!(formatted(fixture!("unformatted")), canonical_text());
    }

    #[test]
    fn crlf_line_endings() {
        assert_eq!(formatted(fixture!("crlf_line_endings")), canonical_text());
    }

    #[test]
    fn multiple_files() {
        let data = fixture!("multiple_files");
        let sheet = sheet(data);
        assert_eq!(sheet.to_string(), text(data));

        assert_eq!(sheet.files.len(), 3);
        assert_eq!(sheet.tracks.len(), 4);
        assert!(matches!(sheet.tracks[0].datatype, Datatype::Mode1_2352));
        assert!(matches!(sheet.tracks[1].datatype, Datatype::Audio));
        assert!(matches!(sheet.tracks[2].datatype, Datatype::Mode2_2352));
        assert!(matches!(sheet.tracks[3].datatype, Datatype::Cdi2352));
        assert_eq!(sheet.tracks[2].indexes.len(), 2);
    }

    // A REM takes the indent of the next non-REM line.
    #[test]
    fn rem_in_track() {
        let data = fixture!("rem_in_track");
        assert_eq!(formatted(data), text(data));
    }

    // An empty token, a title starting with a tab, a title with an inner quote, and unknown
    // filetypes.
    #[test]
    fn quoting() {
        let data = fixture!("quoting");
        let sheet = sheet(data);
        assert_eq!(sheet.to_string(), text(data));

        assert_eq!(sheet.files.len(), 2);
        assert!(matches!(&sheet.files[0].filetype, Filetype::Other(name) if name == "APE"));
        assert!(matches!(&sheet.files[1].filetype, Filetype::Other(name) if name == "wave"));
    }

    #[test]
    fn no_trailing_newline() {
        assert_eq!(formatted(fixture!("no_trailing_newline")), canonical_text());
    }

    #[test]
    fn byte_order_mark() {
        assert!(matches!(
            error(fixture!("byte_order_mark")),
            CueSheetError::CharacterEncoding(_)
        ));
    }

    // The title is encoded as Latin-1.
    #[test]
    fn latin1() {
        assert!(matches!(
            error(fixture!("latin1")),
            CueSheetError::CharacterEncoding(_)
        ));
    }

    #[test]
    fn index_frames_75() {
        assert!(matches!(
            error(fixture!("index_frames_75")),
            CueSheetError::Time(_)
        ));
    }

    #[test]
    fn index_seconds_60() {
        assert!(matches!(
            error(fixture!("index_seconds_60")),
            CueSheetError::Time(_)
        ));
    }

    #[test]
    fn index_minutes_one_digit() {
        assert!(matches!(
            error(fixture!("index_minutes_one_digit")),
            CueSheetError::Time(_)
        ));
    }

    #[test]
    fn index_number_three_digits() {
        assert!(matches!(
            error(fixture!("index_number_three_digits")),
            CueSheetError::IndexNumber(_)
        ));
    }

    // The INDEX has a number but no time.
    #[test]
    fn index_one_argument() {
        assert!(matches!(
            error(fixture!("index_one_argument")),
            CueSheetError::ParseCommand(_)
        ));
    }

    #[test]
    fn index_before_track() {
        assert!(matches!(
            error(fixture!("index_before_track")),
            CueSheetError::IndexOutsideTrack(_)
        ));
    }

    #[test]
    fn track_number_zero() {
        assert!(matches!(
            error(fixture!("track_number_zero")),
            CueSheetError::TrackNumber(_)
        ));
    }

    #[test]
    fn track_number_100() {
        assert!(matches!(
            error(fixture!("track_number_100")),
            CueSheetError::TrackNumber(_)
        ));
    }

    #[test]
    fn unknown_datatype() {
        assert!(matches!(
            error(fixture!("unknown_datatype")),
            CueSheetError::Datatype(_)
        ));
    }

    #[test]
    fn no_tracks() {
        assert!(matches!(
            error(fixture!("no_tracks")),
            CueSheetError::NoTracks
        ));
    }

    // A `;` comment line, which is not a cue sheet command.
    #[test]
    fn unknown_command() {
        assert!(matches!(
            error(fixture!("unknown_command")),
            CueSheetError::UnknownCommand(_)
        ));
    }

    #[test]
    fn unmatched_quote() {
        assert!(matches!(
            error(fixture!("unmatched_quote")),
            CueSheetError::UnmatchedQuote
        ));
    }

    #[test]
    fn filename_with_directory() {
        assert!(matches!(
            error(fixture!("filename_with_directory")),
            CueSheetError::Filename(_)
        ));
    }
}
