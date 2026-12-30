use std::fs::Permissions;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use nix::unistd::{PathconfVar, pathconf};
use tempfile::Builder;

use crate::tools::itunes_cover_art_downloader::finder::{Api, Artwork, Title};

const MODE: u32 = 0o666;
/// The longest file name of a file system that sets no limit.
const DEFAULT_NAME_MAX: usize = 255;

/// The name a saved artwork gets: its title and label, then its URL's extension.
struct ArtworkName {
    stem: String,
    extension: String,
}

impl ArtworkName {
    fn new(title: &Title, artwork: &Artwork) -> Self {
        Self {
            stem: format!("{title} ({})", artwork.label)
                .replace('/', "_")
                .replace('\0', ""),
            extension: Path::new(artwork.url.path())
                .extension()
                .map_or_default(|extension| format!(".{}", extension.to_string_lossy())),
        }
    }

    /// The name of the `copy`th artwork so named, its stem cut to fit in `max_bytes`.
    fn numbered(&self, copy: usize, max_bytes: usize) -> String {
        let ending = if copy == 1 {
            self.extension.clone()
        } else {
            format!(" {copy}{}", self.extension)
        };
        let end = self
            .stem
            .floor_char_boundary(max_bytes.saturating_sub(ending.len()));
        format!("{}{ending}", &self.stem[..end])
    }
}

/// Downloads `artwork` into the current directory under the first of its names that is free, which
/// it returns.
pub fn save(api: &Api, title: &Title, artwork: &Artwork) -> Result<PathBuf> {
    let name = ArtworkName::new(title, artwork);
    let max_bytes = pathconf(".", PathconfVar::NAME_MAX)
        .context("reading the longest file name of the current directory")?
        .map_or(Ok(DEFAULT_NAME_MAX), usize::try_from)?;

    let mut file = Builder::new()
        .prefix(".artwork-")
        .permissions(Permissions::from_mode(MODE))
        .tempfile_in(".")
        .context("creating a temporary file in the current directory")?;
    io::copy(&mut api.download(artwork)?, &mut file)
        .with_context(|| format!("downloading {}", artwork.url))?;

    let mut copy = 1;
    loop {
        let path = PathBuf::from(name.numbered(copy, max_bytes));
        match file.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(taken) if taken.error.kind() == io::ErrorKind::AlreadyExists => {
                file = taken.file;
                copy += 1;
            }
            Err(failed) => {
                return Err(failed.error).with_context(|| format!("saving {}", path.display()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::itunes_cover_art_downloader::finder::Quality;
    use crate::tools::itunes_cover_art_downloader::finder::artwork::{ArtworkLabel, Dimensions};

    fn name(title: &str, url: &str) -> ArtworkName {
        ArtworkName::new(
            &Title::Tv {
                title: title.to_owned(),
                release_year: Some(1999),
            },
            &Artwork {
                label: ArtworkLabel {
                    name: "Poster".to_owned(),
                    dimensions: Some(Dimensions {
                        width: 20,
                        height: 30,
                    }),
                    additional_disc: None,
                },
                url: url.parse().unwrap(),
                quality: Quality::Full,
            },
        )
    }

    #[test]
    fn names_hold_the_title_label_and_extension() {
        let name = name("Face/Off", "https://example.com/a.lsr/b.jpg?c.png");
        assert_eq!(name.numbered(1, 255), "Face_Off (1999) (Poster 20x30).jpg");
        assert_eq!(
            name.numbered(2, 255),
            "Face_Off (1999) (Poster 20x30) 2.jpg"
        );
    }

    #[test]
    fn long_names_are_cut_between_characters() {
        let name = name("ééééé", "https://example.com/a.jpg");
        assert_eq!(name.numbered(1, 9), "éé.jpg");
        assert_eq!(name.numbered(2, 9), "é 2.jpg");
    }
}
