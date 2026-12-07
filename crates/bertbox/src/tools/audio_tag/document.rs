use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use serde_json::{Map, Value};

use crate::source::Source;
use crate::tools::audio_tag::audio_file::AudioFile;
use crate::tools::audio_tag::retag::Edit;
use crate::tools::audio_tag::tags::{Change, Changes, Tag, TagName, Tags, Values};

/// How a JSON document arranges files.
#[derive(Clone, Copy)]
pub enum Layout {
    /// `{path: tags}`.
    Flat,
    /// `{dir/: {album, albumartist, date, genre, tracks: {file: tags}}}`: a directory's
    /// album, albumartist and date are those of each of its tracks, and its albumartist
    /// and genre those of each track that names no artist or genre of its own.
    Structured,
}

impl Layout {
    /// The edits a document in this layout makes, one for each file it names. A string or
    /// a list of strings sets a tag, and `null` deletes it.
    pub fn read(self, source: &Source) -> Result<Vec<Edit>> {
        let value: Value = serde_json::from_reader(BufReader::new(source.open()?))
            .context("parsing input JSON")?;
        let Value::Object(input) = value else {
            bail!("input: expected a JSON object");
        };
        let files = match self {
            Layout::Flat => input,
            Layout::Structured => {
                let mut files = Map::new();
                for (dir, album) in input {
                    let Value::Object(mut album) = album else {
                        bail!("{dir}: expected a JSON object");
                    };
                    let [title, albumartist, date, genre] =
                        ["album", "albumartist", "date", "genre"].map(|name| {
                            album.remove(name).filter(|value| match value {
                                Value::Null => false,
                                Value::String(value) => !value.is_empty(),
                                Value::Array(values) => !values.is_empty(),
                                _ => true,
                            })
                        });
                    let tracks = match album.remove("tracks") {
                        Some(Value::Object(tracks)) => tracks,
                        Some(_) => bail!("{dir}: expected a JSON object"),
                        None => Map::new(),
                    };
                    for (name, tags) in tracks {
                        let path = Path::new(&dir).join(&name).to_string_lossy().into_owned();
                        let Value::Object(mut tags) = tags else {
                            bail!("{path}: expected a JSON object");
                        };
                        if let Some(title) = &title {
                            tags.insert("album".to_owned(), title.clone());
                        }
                        if let Some(albumartist) = &albumartist {
                            tags.insert("albumartist".to_owned(), albumartist.clone());
                            tags.entry("artist").or_insert_with(|| albumartist.clone());
                        }
                        if let Some(date) = &date {
                            tags.insert("date".to_owned(), date.clone());
                        }
                        if let Some(genre) = &genre {
                            tags.entry("genre").or_insert_with(|| genre.clone());
                        }
                        files.insert(path, Value::Object(tags));
                    }
                }
                files
            }
        };
        files
            .into_iter()
            .map(|(path, tags)| {
                let Value::Object(tags) = tags else {
                    bail!("{path}: expected a JSON object");
                };
                let changes = tags
                    .into_iter()
                    .map(|(name, value)| {
                        let name = TagName::new(&name);
                        let values = match value {
                            Value::Null => return Ok(Change::Delete { name }),
                            Value::String(value) => vec![value],
                            Value::Array(values) => values
                                .into_iter()
                                .map(|value| match value {
                                    Value::String(value) => Ok(value),
                                    _ => bail!("{path}: tag values must be strings"),
                                })
                                .collect::<Result<Vec<String>>>()?,
                            _ => bail!(
                                "{path}: tag values must be strings, lists of strings, or null"
                            ),
                        };
                        Ok(Change::Set {
                            name,
                            values: Values::from(values),
                        })
                    })
                    .collect::<Result<Changes>>()?;
                Ok(Edit {
                    file: AudioFile::at(PathBuf::from(path)),
                    changes,
                })
            })
            .collect()
    }
}

/// The tags of audio files, as the JSON document of a layout.
pub enum Document {
    /// Tags by file path.
    Flat(BTreeMap<String, Tags>),
    /// Albums by directory path, each ending in `/`.
    Structured(BTreeMap<String, Album>),
}

impl Document {
    /// Read the tags of `files` and arrange them in `layout`.
    pub fn of(files: &[AudioFile], layout: Layout) -> Result<Self> {
        match layout {
            Layout::Flat => {
                let files = files
                    .iter()
                    .map(|file| Ok((file.path().to_string_lossy().into_owned(), file.tags()?)))
                    .collect::<Result<_>>()?;
                Ok(Document::Flat(files))
            }
            Layout::Structured => {
                let mut dirs: BTreeMap<PathBuf, Tracks> = BTreeMap::new();
                for file in files {
                    let tags = file.tags()?;
                    let (Some(dir), Some(name)) = (file.path().parent(), file.path().file_name())
                    else {
                        continue;
                    };
                    dirs.entry(dir.to_path_buf()).or_default().0.push(Track {
                        file_name: name.to_string_lossy().into_owned(),
                        tags,
                    });
                }
                let albums = dirs
                    .into_iter()
                    .map(|(dir, tracks)| {
                        let album = Album::new(&dir, tracks)?;
                        Ok((format!("{}/", dir.display()), album))
                    })
                    .collect::<Result<_>>()?;
                Ok(Document::Structured(albums))
            }
        }
    }

    /// Write as indented JSON to `output`, or to stdout.
    pub fn write(&self, output: Option<&Path>) -> Result<()> {
        match output {
            Some(path) => {
                let mut file = std::fs::File::create(path)
                    .with_context(|| format!("creating {}", path.display()))?;
                serde_json::to_writer_pretty(&mut file, self)?;
            }
            None => {
                let mut stdout = io::stdout().lock();
                serde_json::to_writer_pretty(&mut stdout, self)?;
                writeln!(stdout)?;
            }
        }
        Ok(())
    }
}

impl Serialize for Document {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Document::Flat(files) => files.serialize(serializer),
            Document::Structured(albums) => albums.serialize(serializer),
        }
    }
}

/// A directory of the structured layout.
pub struct Album {
    /// The album, albumartist, date and genre its tracks share, lifted out of them.
    shared: Tags,
    /// In track order.
    tracks: Tracks,
}

impl Album {
    /// The album of the tracks in `dir`. Their album, albumartist and date must not
    /// differ, nor may two share a track number; a genre is the album's only when every
    /// track with one agrees on it.
    fn new(dir: &Path, tracks: Tracks) -> Result<Self> {
        let Tracks(tracks) = tracks;
        let mut tracknumbers: HashMap<&[String], &str> = HashMap::new();
        for track in &tracks {
            if let Some(tracknumber) = track.tags.get(&TagName::TRACKNUMBER)
                && let Some(previous) = tracknumbers.insert(tracknumber, &track.file_name)
            {
                bail!(
                    "duplicate tracknumber '{}' in {}: {previous} and {}",
                    tracknumber.join("; "),
                    dir.display(),
                    track.file_name
                );
            }
        }
        let [albums, albumartists, dates, genres] = [
            TagName::ALBUM,
            TagName::ALBUMARTIST,
            TagName::DATE,
            TagName::GENRE,
        ]
        .map(|name| {
            tracks
                .iter()
                .filter_map(|track| track.tags.get(&name).map(|values| &values[..]))
                .collect::<BTreeSet<&[String]>>()
        });
        for (what, values) in [
            ("albums", &albums),
            ("albumartists", &albumartists),
            ("dates", &dates),
        ] {
            if values.len() > 1 {
                bail!("differing {what} in {}: {values:?}", dir.display());
            }
        }
        let mut shared = Tags::default();
        for (name, values) in [
            (TagName::ALBUM, &albums),
            (TagName::ALBUMARTIST, &albumartists),
            (TagName::DATE, &dates),
        ] {
            if let Some(values) = values.first() {
                shared.set(name, Values::from(values.to_vec()));
            }
        }
        if let (1, Some(values)) = (genres.len(), genres.first()) {
            shared.set(TagName::GENRE, Values::from(values.to_vec()));
        }

        let mut tracks: Vec<Track> = tracks
            .into_iter()
            .map(|mut track| {
                track.tags.remove(&TagName::ALBUM);
                track.tags.remove(&TagName::ALBUMARTIST);
                track.tags.remove(&TagName::DATE);
                if shared.get(&TagName::GENRE).is_some() {
                    track.tags.remove(&TagName::GENRE);
                }
                if track.tags.get(&TagName::ARTIST) == shared.get(&TagName::ALBUMARTIST) {
                    track.tags.remove(&TagName::ARTIST);
                }
                track
            })
            .collect();
        // Numeric track numbers in order, a missing one first, anything else last.
        tracks.sort_by_cached_key(|track| {
            let number = track.tags.get(&TagName::TRACKNUMBER);
            let order = match number.map(|values| &values[..]) {
                None => 0,
                Some([number])
                    if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) =>
                {
                    number.parse().unwrap_or(u128::MAX)
                }
                Some(_) => u128::MAX,
            };
            (order, track.file_name.clone())
        });
        Ok(Album {
            shared,
            tracks: Tracks(tracks),
        })
    }
}

impl Serialize for Album {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        for name in [
            TagName::ALBUM,
            TagName::ALBUMARTIST,
            TagName::DATE,
            TagName::GENRE,
        ] {
            if let Some(values) = self.shared.get(&name) {
                map.serialize_entry(name.as_str(), values)?;
            }
        }
        map.serialize_entry("tracks", &self.tracks)?;
        map.end()
    }
}

/// A file's tags, as one of the tracks of its directory.
struct Track {
    file_name: String,
    tags: Tags,
}

/// The tracks of a directory: a JSON object of tags by file name, in their order.
#[derive(Default)]
struct Tracks(Vec<Track>);

impl Serialize for Tracks {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for track in &self.0 {
            map.serialize_entry(&track.file_name, &track.tags)?;
        }
        map.end()
    }
}

/// A JSON object of values by tag name.
impl Serialize for Tags {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.iter().len()))?;
        for Tag { name, values } in self.iter() {
            map.serialize_entry(name.as_str(), values)?;
        }
        map.end()
    }
}

/// A single value as a string, several as a list.
impl Serialize for Values {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self[..] {
            [value] => serializer.serialize_str(value),
            values => values.serialize(serializer),
        }
    }
}
