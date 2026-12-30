use std::ffi::OsString;
use std::fs::{self, File, FileTimes};
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::atomic_write;
use crate::tools::camera_organize::camera_file::Medium;
use crate::tools::camera_organize::capture_date::CaptureDate;

/// Photos and videos filed by the day they were taken.
pub struct Library {
    root: PathBuf,
}

impl Library {
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The free path that the photo or video at `source` belongs at.
    pub fn place_for(
        &self,
        source: &Path,
        medium: Medium,
        captured: Option<CaptureDate>,
    ) -> Result<PathBuf> {
        let directory = self
            .root
            .join(match medium {
                Medium::Photo => "Photos",
                Medium::Video => "Videos",
            })
            .join(captured.map_or_else(|| PathBuf::from("unknown"), CaptureDate::directory));
        let mut stem = source
            .file_stem()
            .with_context(|| format!("no file name: {}", source.display()))?
            .to_owned();
        let extension = source.extension().map_or_default(|extension| {
            let mut dotted = OsString::from(".");
            dotted.push(extension.to_ascii_lowercase());
            dotted
        });
        loop {
            let mut name = stem.clone();
            name.push(&extension);
            let place = directory.join(name);
            if !place
                .try_exists()
                .with_context(|| format!("looking for {}", place.display()))?
            {
                return Ok(place);
            }
            stem.push("_");
        }
    }
}

/// Copies the file at `source` to `place`, modification time included.
pub fn copy(source: &Path, place: &Path) -> Result<()> {
    create_directory_of(place)?;
    let copying = || format!("copying {} to {}", source.display(), place.display());
    let temp = atomic_write::sibling(".camera-organize-", place)?;
    fs::copy(source, &temp).with_context(copying)?;
    let metadata = fs::metadata(source).with_context(copying)?;
    let times = FileTimes::new()
        .set_accessed(metadata.accessed()?)
        .set_modified(metadata.modified()?);
    File::open(&temp)
        .and_then(|file| file.set_times(times))
        .with_context(copying)?;
    temp.persist_noclobber(place).with_context(copying)
}

/// Moves the file at `source` to `place`, which may be on another file system.
pub fn relocate(source: &Path, place: &Path) -> Result<()> {
    create_directory_of(place)?;
    match fs::rename(source, place) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            copy(source, place)?;
            fs::remove_file(source).with_context(|| format!("removing {}", source.display()))
        }
        moved => {
            moved.with_context(|| format!("moving {} to {}", source.display(), place.display()))
        }
    }
}

fn create_directory_of(place: &Path) -> Result<()> {
    let directory = place
        .parent()
        .with_context(|| format!("no directory: {}", place.display()))?;
    fs::create_dir_all(directory).with_context(|| format!("creating {}", directory.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taken_places_are_never_reused() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let library = Library::new(dir.path().join("library"));
        let source = dir.path().join("a.b.JPG");
        for name in ["a.b.jpg", "a.b_.jpg", "a.b__.jpg"] {
            fs::write(&source, name)?;
            let place = library.place_for(&source, Medium::Photo, None)?;
            assert_eq!(place, dir.path().join("library/Photos/unknown").join(name));
            relocate(&source, &place)?;
            assert!(!source.exists());
            assert_eq!(fs::read_to_string(&place)?, name);
        }
        Ok(())
    }

    #[test]
    fn copies_keep_the_source_and_its_modification_time() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("a.mp4");
        fs::write(&source, "video")?;
        let modified = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        File::options()
            .write(true)
            .open(&source)?
            .set_modified(modified)?;
        let place = dir.path().join("library/a.mp4");
        copy(&source, &place)?;
        assert!(source.exists());
        assert_eq!(fs::metadata(&place)?.modified()?, modified);
        Ok(())
    }
}
