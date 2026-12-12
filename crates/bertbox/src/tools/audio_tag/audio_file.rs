use std::fs::File;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{AudioFile as _, FileType, TaggedFileExt};
use lofty::flac::FlacFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OpusFile, SpeexFile, VorbisFile};
use lofty::probe::Probe;
use lofty::tag::{ItemKey, ItemValue, Tag, TagExt, TagItem, TagType};

use crate::tools::audio_tag::tags::{self, TagName, Tags};
use crate::walk;

const EXTENSIONS: [&str; 8] = ["aac", "ape", "flac", "m4a", "mp3", "ogg", "opus", "wav"];

/// A file whose text tags are read and written under the same names whatever its format:
/// the Vorbis comment name of a tag where one exists.
#[derive(Clone)]
pub struct AudioFile(PathBuf);

impl AudioFile {
    /// The file at `path`; whether it holds audio is found when its tags are read.
    pub const fn at(path: PathBuf) -> Self {
        Self(path)
    }

    /// The files with an audio extension under `root`, sorted by directory, then name.
    pub fn under(root: &Path) -> Result<Vec<Self>> {
        let mut files = Vec::new();
        for entry in walk::entries(root) {
            let path = entry?.into_path();
            if path.is_file()
                && path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| {
                        EXTENSIONS.contains(&extension.to_lowercase().as_str())
                    })
            {
                files.push(path);
            }
        }
        files.sort_by(|a, b| (a.parent(), a.file_name()).cmp(&(b.parent(), b.file_name())));
        Ok(files.into_iter().map(Self).collect())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn tags(&self) -> Result<Tags> {
        let mut tags = Tags::default();
        match Store::read(&self.0)? {
            Store::Vorbis(comments) => {
                for (key, value) in comments.items() {
                    tags.add(TagName::new(key), value.to_owned());
                }
            }
            Store::Generic(tag) => {
                for item in tag.items() {
                    if let ItemValue::Text(value) | ItemValue::Locator(value) = item.value() {
                        let key = item.key();
                        let name = key
                            .map_key(TagType::VorbisComments)
                            .or_else(|| key.map_key(tag.tag_type()))
                            .map_or_else(|| format!("{key:?}"), str::to_owned);
                        tags.add(TagName::new(&name), value.clone());
                    }
                }
            }
        }
        Ok(tags)
    }

    /// Replace every text tag in the file with `tags`.
    pub fn retag(&self, tags: &Tags) -> Result<()> {
        let path = &self.0;
        let options = WriteOptions::default();
        match Store::read(path)? {
            Store::Vorbis(mut comments) => {
                drop(comments.take_items());
                for tags::Tag { name, values } in tags.iter() {
                    for value in values.iter() {
                        comments.push(name.as_str().to_uppercase(), value.clone());
                    }
                }
                comments
                    .save_to_path(path, options)
                    .with_context(|| format!("writing tags to {}", path.display()))?;
            }
            Store::Generic(mut tag) => {
                let tag_type = tag.tag_type();
                tag.retain(|item| {
                    !matches!(item.value(), ItemValue::Text(_) | ItemValue::Locator(_))
                });
                for tags::Tag { name, values } in tags.iter() {
                    let name = name.as_str();
                    let Some(key) =
                        ItemKey::from_key(TagType::VorbisComments, &name.to_uppercase())
                            .or_else(|| ItemKey::from_key(tag_type, &name.to_uppercase()))
                            .or_else(|| ItemKey::from_key(tag_type, name))
                    else {
                        bail!("{name} is not supported in {tag_type:?} tags");
                    };
                    for value in values.iter() {
                        if !tag.push(TagItem::new(key, ItemValue::Text(value.clone()))) {
                            bail!("{name} is not supported in {tag_type:?} tags");
                        }
                    }
                }
                tag.save_to_path(path, options)
                    .with_context(|| format!("writing tags to {}", path.display()))?;
            }
        }
        Ok(())
    }
}

/// Where a file keeps its tags. Vorbis comments are kept raw so every key survives; other
/// formats go through lofty's generic tag, which keeps unmapped items aside and restores
/// them on save.
enum Store {
    Vorbis(VorbisComments),
    Generic(Tag),
}

impl Store {
    fn read(path: &Path) -> Result<Self> {
        let opening = || format!("opening {}", path.display());
        let reading = || format!("reading tags from {}", path.display());
        let probe = Probe::open(path)
            .with_context(opening)?
            .guess_file_type()
            .with_context(opening)?;
        let options = ParseOptions::default();
        let comments = match probe.file_type() {
            Some(FileType::Flac) => {
                let mut file = File::open(path).with_context(opening)?;
                FlacFile::read_from(&mut file, options)
                    .with_context(reading)?
                    .vorbis_comments()
                    .cloned()
                    .unwrap_or_default()
            }
            Some(FileType::Opus) => {
                let mut file = File::open(path).with_context(opening)?;
                OpusFile::read_from(&mut file, options)
                    .with_context(reading)?
                    .vorbis_comments()
                    .clone()
            }
            Some(FileType::Vorbis) => {
                let mut file = File::open(path).with_context(opening)?;
                VorbisFile::read_from(&mut file, options)
                    .with_context(reading)?
                    .vorbis_comments()
                    .clone()
            }
            Some(FileType::Speex) => {
                let mut file = File::open(path).with_context(opening)?;
                SpeexFile::read_from(&mut file, options)
                    .with_context(reading)?
                    .vorbis_comments()
                    .clone()
            }
            _ => {
                let tagged = probe.read().with_context(reading)?;
                let tag = tagged.primary_tag().map_or_else(
                    || Tag::new(tagged.primary_tag_type()),
                    std::clone::Clone::clone,
                );
                return Ok(Self::Generic(tag));
            }
        };
        Ok(Self::Vorbis(comments))
    }
}
