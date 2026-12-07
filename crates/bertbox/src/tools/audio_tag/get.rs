use std::io::{self, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use crate::tools::audio_tag::audio_file::AudioFile;
use crate::tools::audio_tag::tags::{Tag, Tags};

/// Tag names selected by globs, matched against the whole name regardless of case; no
/// globs select every tag.
pub struct Selection(GlobSet);

impl Selection {
    pub fn new(globs: &[String]) -> Result<Self> {
        let mut set = GlobSetBuilder::new();
        for glob in globs {
            let glob = GlobBuilder::new(glob)
                .case_insensitive(true)
                .build()
                .with_context(|| format!("invalid tag pattern: {glob}"))?;
            set.add(glob);
        }
        Ok(Self(set.build().context("building tag patterns")?))
    }

    /// The tags of `tags` whose names are selected.
    fn of<'a>(&'a self, tags: &'a Tags) -> impl Iterator<Item = Tag<'a>> {
        tags.iter()
            .filter(|tag| self.0.is_empty() || self.0.is_match(tag.name.as_str()))
    }
}

/// What is printed for each selected tag.
#[derive(Clone, Copy)]
pub enum Output {
    /// Each of its values.
    Values,
    /// Its name.
    Names,
}

/// Print the selected tags of files, and of every audio file under directories, one line
/// per value or per name.
pub struct Get {
    pub paths: Vec<PathBuf>,
    pub selection: Selection,
    pub output: Output,
}

impl Get {
    pub fn run(&self) -> Result<()> {
        let mut stdout = io::stdout().lock();
        for path in &self.paths {
            let files = if path.is_dir() {
                AudioFile::under(path)?
            } else if path.is_file() {
                vec![AudioFile::at(path.clone())]
            } else {
                bail!("path does not exist: {}", path.display());
            };
            for file in files {
                let tags = file.tags()?;
                for Tag { name, values } in self.selection.of(&tags) {
                    match self.output {
                        Output::Values => {
                            for value in values.iter() {
                                writeln!(stdout, "{value}")?;
                            }
                        }
                        Output::Names => writeln!(stdout, "{}", name.as_str())?,
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Selection;
    use crate::tools::audio_tag::tags::{TagName, Tags, Values};

    #[test]
    fn literal_matches_whole_name() {
        let mut tags = Tags::default();
        for name in ["artist", "albumartist", "artistsort"] {
            tags.set(TagName::new(name), Values::default());
        }
        let selection = Selection::new(&["artist".to_owned()]).unwrap();
        let selected: Vec<&str> = selection.of(&tags).map(|tag| tag.name.as_str()).collect();
        assert_eq!(selected, ["artist"]);
    }

    #[test]
    fn case_is_ignored() {
        let mut tags = Tags::default();
        tags.set(TagName::new("genre"), Values::default());
        let selection = Selection::new(&["GENRE".to_owned()]).unwrap();
        let selected: Vec<&str> = selection.of(&tags).map(|tag| tag.name.as_str()).collect();
        assert_eq!(selected, ["genre"]);
    }

    #[test]
    fn wildcards() {
        let mut tags = Tags::default();
        for name in [
            "albumartist",
            "discnumber",
            "disnumber",
            "genre",
            "musicbrainz_trackid",
        ] {
            tags.set(TagName::new(name), Values::default());
        }
        let globs = ["*artist*", "musicbrainz_*", "dis?number"].map(str::to_owned);
        let selection = Selection::new(&globs).unwrap();
        let selected: Vec<&str> = selection.of(&tags).map(|tag| tag.name.as_str()).collect();
        assert_eq!(
            selected,
            ["albumartist", "discnumber", "musicbrainz_trackid"]
        );
    }

    #[test]
    fn any_glob_selects() {
        let mut tags = Tags::default();
        for name in ["title", "genre", "artist"] {
            tags.set(TagName::new(name), Values::default());
        }
        let selection = Selection::new(&["title".to_owned(), "genre".to_owned()]).unwrap();
        let selected: Vec<&str> = selection.of(&tags).map(|tag| tag.name.as_str()).collect();
        assert_eq!(selected, ["title", "genre"]);
    }

    #[test]
    fn no_globs_select_everything() {
        let mut tags = Tags::default();
        tags.set(TagName::new("genre"), Values::default());
        let selection = Selection::new(&[]).unwrap();
        assert_eq!(selection.of(&tags).count(), 1);
    }
}
