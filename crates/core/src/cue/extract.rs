//! A port of binchunker for Unix (bchunk) 1.2.2 by Heikki Hannikainen.
//!
//! It reads the cue sheet as the original does, not as a [`CueSheet`](crate::cue::CueSheet), and
//! the track files written are those of the original. Unlike the original, a track without an
//! `INDEX` or with an `INDEX` time that is not mins:secs:frames is an error.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};
use std::num::TryFromIntError;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

const SECTOR_LEN: usize = 2352;
const SECTOR_LEN_I64: i64 = 2352;

const FRAMES_PER_SECOND: i32 = 75;
const SECONDS_PER_MINUTE: i32 = 60;

const WAV_HEADER_LEN: usize = 44;
/// Bytes of a WAV file after its RIFF length field and before its samples.
const WAV_RIFF_OVERHEAD: i64 = 36;
const WAV_FORMAT_LEN: u32 = 16;
const WAV_FORMAT_PCM: u16 = 1;
const WAV_CHANNELS: u16 = 2;
const WAV_SAMPLE_RATE: u32 = 44100;
const WAV_BITS_PER_SAMPLE: u16 = 16;
const WAV_BYTES_PER_FRAME: u16 = WAV_CHANNELS * WAV_BITS_PER_SAMPLE / 8;

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Open {
        path: PathBuf,
        source: io::Error,
    },
    Read {
        path: PathBuf,
        source: io::Error,
    },
    Seek {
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
    TooLarge {
        path: PathBuf,
        source: TryFromIntError,
    },
    Sheet {
        cue: PathBuf,
        source: Box<Self>,
    },
    NoIndexIn {
        cue: PathBuf,
        track: i32,
    },
    NoIndex {
        track: i32,
    },
    NoEnd {
        track: i32,
    },
    BeforeImage {
        track: i32,
    },
    AlreadyExists {
        path: PathBuf,
    },
    Empty,
    TrackSpace,
    TrackNumberSpace,
    IndexSpace,
    IndexNumberSpace,
    IndexBeforeTrack,
    IndexTime {
        time: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open { path, .. } => write!(f, "opening {}", path.display()),
            Self::Read { path, .. } => write!(f, "reading {}", path.display()),
            Self::Seek { path, .. } => write!(f, "seeking in {}", path.display()),
            Self::Create { path, .. } => write!(f, "creating {}", path.display()),
            Self::Write { path, .. } => write!(f, "writing {}", path.display()),
            Self::TooLarge { path, .. } => write!(f, "{} is too large an image", path.display()),
            Self::Sheet { cue, .. } => write!(f, "{}", cue.display()),
            Self::NoIndexIn { cue, track } => {
                write!(f, "{}: track {track} has no INDEX", cue.display())
            }
            Self::NoIndex { track } => write!(f, "track {track} has no INDEX"),
            Self::NoEnd { track } => write!(f, "track {track} has no end"),
            Self::BeforeImage { track } => write!(f, "track {track} starts before the image"),
            Self::AlreadyExists { path } => write!(f, "{} already exists", path.display()),
            Self::Empty => f.write_str("the cue sheet is empty"),
            Self::TrackSpace => f.write_str("no space after TRACK"),
            Self::TrackNumberSpace => f.write_str("no space after a track number"),
            Self::IndexSpace => f.write_str("no space after INDEX"),
            Self::IndexNumberSpace => f.write_str("no space after an index number"),
            Self::IndexBeforeTrack => f.write_str("INDEX before any TRACK"),
            Self::IndexTime { time } => write!(f, "INDEX time {time:?} is not mins:secs:frames"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Open { source, .. }
            | Self::Read { source, .. }
            | Self::Seek { source, .. }
            | Self::Create { source, .. }
            | Self::Write { source, .. } => Some(source),
            Self::TooLarge { source, .. } => Some(source),
            Self::Sheet { source, .. } => Some(source.as_ref()),
            Self::NoIndexIn { .. }
            | Self::NoIndex { .. }
            | Self::NoEnd { .. }
            | Self::BeforeImage { .. }
            | Self::AlreadyExists { .. }
            | Self::Empty
            | Self::TrackSpace
            | Self::TrackNumberSpace
            | Self::IndexSpace
            | Self::IndexNumberSpace
            | Self::IndexBeforeTrack
            | Self::IndexTime { .. } => None,
        }
    }
}

/// Payload to extract from a MODE2/2352 sector.
#[derive(Clone, Copy, Debug, Default)]
pub enum Mode2 {
    #[default]
    Data,
    Raw,
    Psx,
}

impl Mode2 {
    #[must_use]
    pub const fn from_flags(raw: bool, psx: bool) -> Self {
        if raw {
            Self::Raw
        } else if psx {
            Self::Psx
        } else {
            Self::Data
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Options {
    pub mode2: Mode2,
    /// Write audio tracks as WAV instead of headerless CDR.
    pub wav: bool,
    /// Swap the byte order of audio samples.
    pub swap_audio: bool,
    /// Overwrite track files that exist.
    pub force: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct Track {
    num: i32,
    audio: bool,
    extension: &'static str,
    /// Offset of the written data within each sector.
    bstart: usize,
    /// Bytes written from each sector.
    bsize: usize,
    /// The sector of the track's last `INDEX`.
    startsect: Option<i64>,
    /// The sector before the first `INDEX` of the next track, or the last of the image.
    stopsect: Option<i64>,
}

/// Where a track is in the image.
#[derive(Debug, PartialEq, Eq)]
struct Span {
    /// Byte offset of the first sector.
    offset: u64,
    /// Not positive when the track stops before it starts, which leaves its file without data.
    sectors: i64,
}

impl Track {
    fn path(&self, basename: &OsStr) -> PathBuf {
        let mut fname = basename.as_bytes().to_vec();
        fname.extend_from_slice(two_digits(self.num).as_bytes());
        fname.push(b'.');
        fname.extend_from_slice(self.extension.as_bytes());
        PathBuf::from(OsString::from_vec(fname))
    }

    fn span(&self) -> Result<Span> {
        let startsect = self.startsect.ok_or(Error::NoIndex { track: self.num })?;
        let stopsect = self.stopsect.ok_or(Error::NoEnd { track: self.num })?;
        let offset = u64::try_from(startsect * SECTOR_LEN_I64)
            .ok()
            .ok_or(Error::BeforeImage { track: self.num })?;
        Ok(Span {
            offset,
            sectors: stopsect - startsect + 1,
        })
    }
}

/// Writes a file per track `cue` gives the image `bin` and returns their paths, in track order.
///
/// A track's file is `basename`, its two-digit number, and `.iso` for the data of a data track,
/// `.cdr` or `.wav` for an audio track, or `.ugh` for a track of any other mode, written whole.
/// A track runs from its last `INDEX` to before the first `INDEX` of the next track. Unless
/// `options.force`, nothing is written when any track file exists.
///
/// # Errors
/// Returns an error if `bin` or `cue` cannot be read, a track cannot be placed in the image, or a
/// track file exists or cannot be written.
pub fn tracks(bin: &Path, cue: &Path, basename: &OsStr, options: Options) -> Result<Vec<PathBuf>> {
    let image = File::open(bin).map_err(|source| Error::Open {
        path: bin.to_owned(),
        source,
    })?;
    let sheet = fs::read(cue).map_err(|source| Error::Read {
        path: cue.to_owned(),
        source,
    })?;
    let mut tracks = parse_cue(&sheet, options).map_err(|source| Error::Sheet {
        cue: cue.to_owned(),
        source: Box::new(source),
    })?;

    let mut image = BufReader::new(image);
    if let Some(track) = tracks.last_mut() {
        let len = image.seek(SeekFrom::End(0)).map_err(|source| Error::Seek {
            path: bin.to_owned(),
            source,
        })?;
        let len = i64::try_from(len).map_err(|source| Error::TooLarge {
            path: bin.to_owned(),
            source,
        })?;
        track.stopsect = Some((len - 1) / SECTOR_LEN_I64);
    }

    // Checked for every track first: a track is left without a stop by the one after it
    // having no `INDEX`.
    for track in &tracks {
        if track.startsect.is_none() {
            return Err(Error::NoIndexIn {
                cue: cue.to_owned(),
                track: track.num,
            });
        }
    }
    let spans = tracks
        .iter()
        .map(Track::span)
        .collect::<Result<Vec<Span>>>()
        .map_err(|source| Error::Sheet {
            cue: cue.to_owned(),
            source: Box::new(source),
        })?;
    let paths: Vec<PathBuf> = tracks.iter().map(|track| track.path(basename)).collect();
    if !options.force {
        for path in &paths {
            if path.exists() {
                return Err(Error::AlreadyExists { path: path.clone() });
            }
        }
    }

    for ((track, span), path) in tracks.iter().zip(&spans).zip(&paths) {
        write_track(&mut image, bin, track, span, path, options)?;
    }
    Ok(paths)
}

/// Reads the tracks of a cue sheet.
///
/// The first line is skipped. A track starts at its last `INDEX` and stops one sector before
/// the first `INDEX` of the next track; the last track is left without a stop.
fn parse_cue(cue: &[u8], options: Options) -> Result<Vec<Track>> {
    if cue.is_empty() {
        return Err(Error::Empty);
    }
    let mut tracks: Vec<Track> = Vec::new();

    for line in cue.split_inclusive(|&byte| byte == b'\n').skip(1) {
        let end = line
            .iter()
            .position(|byte| matches!(byte, b'\r' | b'\n' | 0))
            .unwrap_or(line.len());
        let line = &line[..end];

        if let Some(at) = find(line, b"TRACK") {
            let Some((_, rest)) = split_at_space(&line[at..]) else {
                return Err(Error::TrackSpace);
            };
            let Some((num, modes)) = split_at_space(rest) else {
                return Err(Error::TrackNumberSpace);
            };
            tracks.push(track_for_mode(atoi(num), modes, options));
        } else if let Some(at) = find(line, b"INDEX") {
            let Some((_, rest)) = split_at_space(&line[at..]) else {
                return Err(Error::IndexSpace);
            };
            let Some((_, time)) = split_at_space(rest) else {
                return Err(Error::IndexNumberSpace);
            };
            let Some((track, earlier)) = tracks.split_last_mut() else {
                return Err(Error::IndexBeforeTrack);
            };
            let startsect = time2frames(time)?;
            track.startsect = Some(startsect);
            if let Some(previous) = earlier.last_mut()
                && previous.stopsect.is_none()
            {
                previous.stopsect = Some(startsect - 1);
            }
        }
    }

    Ok(tracks)
}

const fn track_for_mode(num: i32, modes: &[u8], options: Options) -> Track {
    let (bstart, bsize, audio, extension) = if modes.eq_ignore_ascii_case(b"MODE1/2352") {
        (16, 2048, false, "iso")
    } else if modes.eq_ignore_ascii_case(b"MODE2/2352") {
        if matches!(options.mode2, Mode2::Raw) {
            (0, 2352, false, "iso")
        } else if matches!(options.mode2, Mode2::Psx) {
            (0, 2336, false, "iso")
        } else {
            (24, 2048, false, "iso")
        }
    } else if modes.eq_ignore_ascii_case(b"MODE2/2336") {
        (16, 2336, false, "iso")
    } else if modes.eq_ignore_ascii_case(b"AUDIO") {
        (0, 2352, true, if options.wav { "wav" } else { "cdr" })
    } else {
        // A mode that is not known is written whole.
        (0, 2352, false, "ugh")
    };
    Track {
        num,
        audio,
        extension,
        bstart,
        bsize,
        startsect: None,
        stopsect: None,
    }
}

fn time2frames(time: &[u8]) -> Result<i64> {
    let mut fields = time.splitn(3, |&byte| byte == b':');
    let (Some(mins), Some(secs), Some(frames)) = (fields.next(), fields.next(), fields.next())
    else {
        return Err(Error::IndexTime {
            time: String::from_utf8_lossy(time).into_owned(),
        });
    };
    let seconds = atoi(mins)
        .wrapping_mul(SECONDS_PER_MINUTE)
        .wrapping_add(atoi(secs));
    Ok(i64::from(
        FRAMES_PER_SECOND
            .wrapping_mul(seconds)
            .wrapping_add(atoi(frames)),
    ))
}

fn atoi(text: &[u8]) -> i32 {
    let mut bytes = text
        .iter()
        .copied()
        .skip_while(|byte| matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
        .peekable();
    let negative = match bytes.peek() {
        Some(b'-') => {
            bytes.next();
            true
        }
        Some(b'+') => {
            bytes.next();
            false
        }
        _ => false,
    };
    let mut value: i64 = 0;
    for byte in bytes.take_while(u8::is_ascii_digit) {
        let digit = i64::from(byte - b'0');
        value = value.saturating_mul(10);
        value = if negative {
            value.saturating_sub(digit)
        } else {
            value.saturating_add(digit)
        };
    }
    // glibc's `atoi` truncates the saturated `long` to an `int`.
    i32::from_le_bytes(value.to_le_bytes()[..4].try_into().expect("four low bytes"))
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn split_at_space(text: &[u8]) -> Option<(&[u8], &[u8])> {
    let space = text.iter().position(|&byte| byte == b' ')?;
    Some((&text[..space], &text[space + 1..]))
}

/// C's `%2.2d`: at least two digits, after any sign.
fn two_digits(num: i32) -> String {
    if num < 0 {
        format!("-{:02}", num.unsigned_abs())
    } else {
        format!("{num:02}")
    }
}

fn write_track(
    image: &mut BufReader<File>,
    bin: &Path,
    track: &Track,
    span: &Span,
    path: &Path,
    options: Options,
) -> Result<()> {
    let file = if options.force {
        File::create(path)
    } else {
        File::create_new(path)
    }
    .map_err(|source| Error::Create {
        path: path.to_owned(),
        source,
    })?;
    let mut file = BufWriter::new(file);

    image
        .seek(SeekFrom::Start(span.offset))
        .map_err(|source| Error::Seek {
            path: bin.to_owned(),
            source,
        })?;

    if track.audio && options.wav {
        file.write_all(&wav_header(
            span.sectors * i64::try_from(track.bsize).expect("sector size fits in i64"),
        ))
        .map_err(|source| Error::Write {
            path: path.to_owned(),
            source,
        })?;
    }

    let mut sector = [0; SECTOR_LEN];
    for _ in 0..span.sectors {
        let whole = read_sector(image, &mut sector).map_err(|source| Error::Read {
            path: bin.to_owned(),
            source,
        })?;
        if !whole {
            break;
        }
        let data = &mut sector[track.bstart..track.bstart + track.bsize];
        if track.audio && options.swap_audio {
            for pair in data.as_chunks_mut::<2>().0 {
                pair.swap(0, 1);
            }
        }
        file.write_all(data).map_err(|source| Error::Write {
            path: path.to_owned(),
            source,
        })?;
    }

    file.flush().map_err(|source| Error::Write {
        path: path.to_owned(),
        source,
    })
}

/// Whether the image had a whole sector left to fill `sector` with.
fn read_sector(image: &mut impl Read, sector: &mut [u8; SECTOR_LEN]) -> io::Result<bool> {
    match image.read_exact(sector) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(error),
    }
}

/// The header of a WAV file holding `data_len` bytes of CD audio. Its lengths wrap to 32 bits
/// as the original's do.
fn wav_header(data_len: i64) -> Vec<u8> {
    let mut header = Vec::with_capacity(WAV_HEADER_LEN);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(data_len + WAV_RIFF_OVERHEAD).to_le_bytes()[..4]);
    header.extend_from_slice(b"WAVE");
    header.extend_from_slice(b"fmt ");
    header.extend_from_slice(&WAV_FORMAT_LEN.to_le_bytes());
    header.extend_from_slice(&WAV_FORMAT_PCM.to_le_bytes());
    header.extend_from_slice(&WAV_CHANNELS.to_le_bytes());
    header.extend_from_slice(&WAV_SAMPLE_RATE.to_le_bytes());
    header.extend_from_slice(&(WAV_SAMPLE_RATE * u32::from(WAV_BYTES_PER_FRAME)).to_le_bytes());
    header.extend_from_slice(&WAV_BYTES_PER_FRAME.to_le_bytes());
    header.extend_from_slice(&WAV_BITS_PER_SAMPLE.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_len.to_le_bytes()[..4]);
    header
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    /// Options with the flags whose first letters (`r`, `p`, `w`, `s`, `f`) are in `flags`.
    fn options(flags: &str) -> Options {
        Options {
            mode2: Mode2::from_flags(flags.contains('r'), flags.contains('p')),
            wav: flags.contains('w'),
            swap_audio: flags.contains('s'),
            force: flags.contains('f'),
        }
    }

    /// A sector whose every byte pair is its sector number, then the pair's index.
    fn sector(number: u8) -> Vec<u8> {
        (0..SECTOR_LEN / 2)
            .flat_map(|pair| [number, u8::try_from(pair % 251).unwrap()])
            .collect()
    }

    const CUE: &str = "FILE \"image.bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n  TRACK 02 AUDIO\r\n    INDEX 00 00:00:02\r\n    INDEX 01 00:00:03\r\n";

    /// A directory holding `image.cue` and the five sectors of `image.bin`, which it returns.
    fn image() -> io::Result<(tempfile::TempDir, Vec<u8>)> {
        let dir = tempfile::tempdir()?;
        let image: Vec<u8> = (0..5).flat_map(sector).collect();
        fs::write(dir.path().join("image.bin"), &image)?;
        fs::write(dir.path().join("image.cue"), CUE)?;
        Ok((dir, image))
    }

    /// Extracts the image of `dir` to files that start `track` in it.
    fn extract(dir: &Path, flags: &str) -> Result<Vec<PathBuf>> {
        tracks(
            &dir.join("image.bin"),
            &dir.join("image.cue"),
            dir.join("track").as_os_str(),
            options(flags),
        )
    }

    /// The error of extracting with `cue` as the cue sheet, with its causes.
    fn extract_error(cue: &str) -> io::Result<String> {
        let (dir, _) = image()?;
        fs::write(dir.path().join("image.cue"), cue)?;
        let message = match extract(dir.path(), "") {
            Ok(written) => format!("{written:?}"),
            Err(error) => {
                let mut message = error.to_string();
                let mut cause = error.source();
                while let Some(error) = cause {
                    message.push_str(": ");
                    message.push_str(&error.to_string());
                    cause = error.source();
                }
                message
            }
        };
        let files = fs::read_dir(dir.path())?.count();
        assert_eq!(files, 2, "nothing is written");
        Ok(message.replace(&format!("{}: ", dir.path().join("image.cue").display()), ""))
    }

    #[test]
    fn time2frames_counts_75_frames_a_second() -> Result<()> {
        assert_eq!(time2frames(b"00:00:00")?, 0);
        assert_eq!(time2frames(b"00:02:00")?, 150);
        assert_eq!(time2frames(b"01:02:03")?, 75 * 62 + 3);
        assert_eq!(time2frames(b"1:2:3:4")?, 75 * 62 + 3);
        assert!(time2frames(b"00:02").is_err());
        assert!(time2frames(b"").is_err());
        Ok(())
    }

    #[test]
    fn atoi_stops_at_the_first_non_digit() {
        assert_eq!(atoi(b"01"), 1);
        assert_eq!(atoi(b"  -12x"), -12);
        assert_eq!(atoi(b"+7"), 7);
        assert_eq!(atoi(b"x1"), 0);
        assert_eq!(atoi(b""), 0);
        assert_eq!(atoi(b"99999999999999999999"), -1);
        assert_eq!(atoi(b"-99999999999999999999"), 0);
    }

    #[test]
    fn two_digits_pads_after_the_sign() {
        assert_eq!(two_digits(1), "01");
        assert_eq!(two_digits(100), "100");
        assert_eq!(two_digits(-1), "-01");
    }

    #[test]
    fn parse_cue_takes_the_last_index_and_stops_before_the_next_first_index() -> Result<()> {
        let tracks = parse_cue(CUE.as_bytes(), options(""))?;
        assert_eq!(
            tracks,
            [
                Track {
                    num: 1,
                    audio: false,
                    extension: "iso",
                    bstart: 24,
                    bsize: 2048,
                    startsect: Some(0),
                    stopsect: Some(1),
                },
                Track {
                    num: 2,
                    audio: true,
                    extension: "cdr",
                    bstart: 0,
                    bsize: 2352,
                    startsect: Some(3),
                    stopsect: None,
                },
            ]
        );
        Ok(())
    }

    #[test]
    fn parse_cue_writes_an_unknown_mode_whole() -> Result<()> {
        let tracks = parse_cue(b"\nTRACK 03 CDG \n", options(""))?;
        assert_eq!(
            (tracks[0].bstart, tracks[0].bsize, tracks[0].extension),
            (0, 2352, "ugh")
        );
        Ok(())
    }

    #[test]
    fn parse_cue_rejects_malformed_lines() {
        let message = |cue: &[u8]| match parse_cue(cue, options("")) {
            Ok(tracks) => format!("{tracks:?}"),
            Err(error) => error.to_string(),
        };
        assert_eq!(message(b""), "the cue sheet is empty");
        assert_eq!(message(b"\nTRACK\n"), "no space after TRACK");
        assert_eq!(message(b"\nTRACK 01\n"), "no space after a track number");
        assert_eq!(
            message(b"\nTRACK 01 AUDIO\nINDEX 01\n"),
            "no space after an index number"
        );
        assert_eq!(message(b"\nINDEX 01 00:00:00\n"), "INDEX before any TRACK");
        assert_eq!(
            message(b"\nTRACK 01 AUDIO\nINDEX 01 00:00\n"),
            "INDEX time \"00:00\" is not mins:secs:frames"
        );
    }

    #[test]
    fn a_track_that_cannot_be_placed_stops_everything() -> io::Result<()> {
        assert_eq!(
            extract_error("x\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\n")?,
            "track 2 has no INDEX"
        );
        assert_eq!(
            extract_error(
                "x\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nTRACK 03 AUDIO\nINDEX 01 00:00:02\n"
            )?,
            "track 2 has no INDEX"
        );
        assert_eq!(
            extract_error("x\nTRACK 01 AUDIO\nINDEX 01 00:00:-1\n")?,
            "track 1 starts before the image"
        );
        assert_eq!(
            extract_error("x\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 01 0:0\n")?,
            "INDEX time \"0:0\" is not mins:secs:frames"
        );
        Ok(())
    }

    #[test]
    fn track_mode_follows_the_options() {
        let layout = |flags: &str, modes: &[u8]| {
            let track = track_for_mode(1, modes, options(flags));
            (track.bstart, track.bsize, track.extension)
        };
        assert_eq!(layout("", b"mode1/2352"), (16, 2048, "iso"));
        assert_eq!(layout("", b"MODE2/2352"), (24, 2048, "iso"));
        assert_eq!(layout("r", b"MODE2/2352"), (0, 2352, "iso"));
        assert_eq!(layout("p", b"MODE2/2352"), (0, 2336, "iso"));
        assert_eq!(layout("rp", b"MODE2/2352"), (0, 2352, "iso"));
        assert_eq!(layout("", b"MODE2/2336"), (16, 2336, "iso"));
        assert_eq!(layout("", b"AUDIO"), (0, 2352, "cdr"));
        assert_eq!(layout("w", b"AUDIO"), (0, 2352, "wav"));
    }

    #[test]
    fn writes_the_data_of_data_tracks_and_the_samples_of_audio_tracks() -> TestResult {
        let (dir, image) = image()?;

        let written = extract(dir.path(), "ws")?;

        let iso_path = dir.path().join("track01.iso");
        let wav_path = dir.path().join("track02.wav");
        assert_eq!(written, [iso_path.clone(), wav_path.clone()]);

        let expected: Vec<u8> = image
            .chunks(SECTOR_LEN)
            .take(2)
            .flat_map(|sector| &sector[24..24 + 2048])
            .copied()
            .collect();
        assert_eq!(fs::read(iso_path)?, expected);

        let wav = fs::read(wav_path)?;
        let audio = &image[3 * SECTOR_LEN..];
        let swapped: Vec<u8> = audio
            .chunks(2)
            .flat_map(|pair| [pair[1], pair[0]])
            .collect();
        let mut expected = b"RIFF".to_vec();
        expected.extend_from_slice(&(u32::try_from(audio.len()).unwrap() + 36).to_le_bytes());
        expected.extend_from_slice(b"WAVEfmt ");
        expected.extend_from_slice(&[16, 0, 0, 0, 1, 0, 2, 0]);
        expected.extend_from_slice(&44100_u32.to_le_bytes());
        expected.extend_from_slice(&176_400_u32.to_le_bytes());
        expected.extend_from_slice(&[4, 0, 16, 0]);
        expected.extend_from_slice(b"data");
        expected.extend_from_slice(&(u32::try_from(audio.len()).unwrap()).to_le_bytes());
        expected.extend_from_slice(&swapped);
        assert_eq!(wav, expected);
        Ok(())
    }

    #[test]
    fn an_existing_track_file_stops_everything_without_force() -> TestResult {
        let (dir, _) = image()?;
        let existing = dir.path().join("track02.cdr");
        fs::write(&existing, b"old")?;

        let error = extract(dir.path(), "").map(drop).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("{} already exists", existing.display())
        );
        assert!(!dir.path().join("track01.iso").exists());
        assert_eq!(fs::read(&existing)?, b"old");

        extract(dir.path(), "f")?;
        assert_eq!(fs::read(&existing)?.len(), 2 * SECTOR_LEN);
        Ok(())
    }

    #[test]
    fn missing_image_is_an_error() -> io::Result<()> {
        let (dir, _) = image()?;
        fs::remove_file(dir.path().join("image.bin"))?;
        assert!(extract(dir.path(), "").is_err());
        Ok(())
    }
}
