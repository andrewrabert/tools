use std::io::{self, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use crate::tools::audio_tag::dump;
use crate::tools::audio_tag::tags::Tags;

/// Tag names selected by globs, matched against the whole name regardless of case; no
/// globs select every tag.
struct Selection(GlobSet);

impl Selection {
    fn new(globs: &[String]) -> Result<Self> {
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

    fn contains(&self, name: &str) -> bool {
        self.0.is_empty() || self.0.is_match(name)
    }
}

/// What is printed for each matching tag.
#[derive(Clone, Copy)]
pub enum Output {
    /// Each of its values.
    Values,
    /// Its name.
    Names,
}

/// Print the tags matching any of `patterns`, or every tag when there are none, one line
/// per value or per name.
pub fn get(paths: &[PathBuf], patterns: &[String], output: Output) -> Result<()> {
    let selection = Selection::new(patterns)?;
    let mut stdout = io::stdout().lock();
    for path in paths {
        let files = if path.is_dir() {
            dump::audio_files(path)?
        } else if path.is_file() {
            vec![path.clone()]
        } else {
            bail!("path does not exist: {}", path.display());
        };
        for file in files {
            let tags = Tags::read(&file)?;
            for (name, values) in tags.iter() {
                if !selection.contains(name) {
                    continue;
                }
                match output {
                    Output::Values => {
                        for value in values {
                            writeln!(stdout, "{value}")?;
                        }
                    }
                    Output::Names => writeln!(stdout, "{name}")?,
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Selection;

    fn selects(globs: &[&str], name: &str) -> bool {
        let globs: Vec<String> = globs.iter().map(|glob| (*glob).to_owned()).collect();
        Selection::new(&globs).unwrap().contains(name)
    }

    #[test]
    fn literal_matches_whole_name() {
        assert!(selects(&["artist"], "artist"));
        assert!(!selects(&["artist"], "albumartist"));
        assert!(!selects(&["artist"], "artistsort"));
    }

    #[test]
    fn case_is_ignored() {
        assert!(selects(&["GENRE"], "genre"));
    }

    #[test]
    fn wildcards() {
        assert!(selects(&["*artist*"], "albumartist"));
        assert!(selects(&["musicbrainz_*"], "musicbrainz_trackid"));
        assert!(!selects(&["musicbrainz_*"], "genre"));
        assert!(selects(&["dis?number"], "discnumber"));
        assert!(!selects(&["dis?number"], "disnumber"));
    }

    #[test]
    fn any_glob_selects() {
        assert!(selects(&["title", "genre"], "genre"));
        assert!(!selects(&["title", "genre"], "artist"));
    }

    #[test]
    fn no_globs_select_everything() {
        assert!(selects(&[], "genre"));
    }
}
