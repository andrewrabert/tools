use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Error, Result, bail};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, ZonedDateTime};

use crate::ffmpeg;

/// EXIF tags that hold when a photo was taken, most trusted first.
const EXIF_TAGS: [&str; 2] = ["Exif.Image.DateTime", "Exif.Photo.DateTimeOriginal"];

/// The day a photo or video was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureDate(Date);

/// Somewhere the date of the file at a path may be told.
type Source = fn(&Path) -> Result<Option<CaptureDate>>;

/// What was learned about when a photo or video was taken.
pub struct Dating {
    pub captured: Option<CaptureDate>,
    /// Why sources that should have told the date did not.
    pub failures: Vec<Error>,
}

impl Dating {
    /// Asks the EXIF metadata, the container metadata and the name of the file at `path`, in
    /// that order, until one tells the date.
    pub fn of(path: &Path) -> Self {
        let sources: [Source; 3] = [
            CaptureDate::from_exif,
            CaptureDate::from_container,
            |path| CaptureDate::from_name(path, ZonedDateTime::now().datetime()).map(Some),
        ];
        let mut failures = Vec::new();
        for source in sources {
            match source(path) {
                Ok(None) => {}
                Ok(captured) => return Self { captured, failures },
                Err(error) => failures.push(error),
            }
        }
        Self {
            captured: None,
            failures,
        }
    }
}

impl CaptureDate {
    fn from_exif(path: &Path) -> Result<Option<Self>> {
        for tag in EXIF_TAGS {
            let output = Command::new("exiv2")
                .args(["--key", tag, "-Pv", "--"])
                .arg(path)
                .stdin(Stdio::null())
                .output()
                .context("running exiv2")?;
            // exiv2 fails alike on a file without the tag and on one that holds no metadata.
            if !output.status.success() {
                continue;
            }
            let value = String::from_utf8_lossy(&output.stdout);
            let value = value.trim();
            if !matches!(value, "" | "(0)") {
                let taken = DateTime::strptime("%Y:%m:%d %H:%M:%S", value)
                    .with_context(|| format!("invalid {tag} {value:?}"))?;
                return Ok(Some(Self(taken.date())));
            }
        }
        Ok(None)
    }

    fn from_container(path: &Path) -> Result<Option<Self>> {
        let created = ffmpeg::creation_time(path)?;
        Ok(created.map(|created| Self(created.to_zoned_datetime(TimeZone::UTC).date())))
    }

    /// The date in a name such as `IMG_20240131_120000.jpg`, or that starts with a Unix time.
    /// It must lie within the five years before `now`, or it is taken for some other number.
    fn from_name(path: &Path, now: DateTime) -> Result<Self> {
        let name = path
            .file_name()
            .context("the path has no file name")?
            .to_string_lossy();
        let dated = ["DOC", "IMG", "VID"]
            .iter()
            .find_map(|prefix| name.strip_prefix(prefix)?.strip_prefix(['-', '_']));
        let taken = if let Some(dated) = dated {
            let digits = dated.get(..8).unwrap_or(dated);
            Date::strptime("%Y%m%d", digits)
                .with_context(|| format!("no date in the name {name:?}"))?
                .to_datetime(jiff::civil::Time::midnight())
        } else if let Some(seconds) = name
            .get(..10)
            .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
        {
            Timestamp::from_second(seconds.parse()?)?
                .to_zoned_datetime(TimeZone::system())
                .datetime()
        } else {
            bail!("no date in the name {name:?}");
        };
        if taken > now.checked_add(1.day())? {
            bail!("the date in the name {name:?} is in the future");
        }
        if taken < now.checked_sub((5 * 52).weeks())? {
            bail!("the date in the name {name:?} is too old");
        }
        Ok(Self(taken.date()))
    }

    /// The directory of the day, as `YYYY/MM/DD`.
    pub fn directory(self) -> PathBuf {
        PathBuf::from(self.0.strftime("%Y/%m/%d").to_string())
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn from_name(name: &str) -> Result<CaptureDate> {
        CaptureDate::from_name(Path::new(name), date(2024, 6, 1).at(12, 0, 0, 0))
    }

    #[test]
    fn names_tell_the_date() {
        for name in ["IMG_20240131_120000.jpg", "VID-20240131-WA0001.mp4"] {
            assert_eq!(
                from_name(name).unwrap(),
                CaptureDate(date(2024, 1, 31)),
                "{name}"
            );
        }
        // Noon in UTC, which is the same day in most time zones.
        assert_eq!(
            from_name("1706702400123.jpg").unwrap(),
            CaptureDate(date(2024, 1, 31))
        );
    }

    #[test]
    fn implausible_names_are_refused() {
        for name in [
            "IMG_1234.jpg",
            "IMG_20241331.jpg",
            "IMG_20240701.jpg",
            "IMG_20100101.jpg",
            "holiday.jpg",
            "0000000001.jpg",
        ] {
            assert!(from_name(name).is_err(), "{name}");
        }
    }

    #[test]
    fn directories_are_zero_padded() {
        assert_eq!(
            CaptureDate(date(2024, 1, 2)).directory(),
            Path::new("2024/01/02")
        );
    }
}
