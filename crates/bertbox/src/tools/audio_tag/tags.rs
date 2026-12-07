use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::Deref;

/// A tag's name: lowercase whatever case it was given in, and ordered for display with
/// the best-known names first and the rest alphabetically.
#[derive(Clone, PartialEq, Eq)]
pub struct TagName(Cow<'static, str>);

impl TagName {
    pub const TITLE: Self = Self(Cow::Borrowed("title"));
    pub const TRACKNUMBER: Self = Self(Cow::Borrowed("tracknumber"));
    pub const ARTIST: Self = Self(Cow::Borrowed("artist"));
    pub const ALBUM: Self = Self(Cow::Borrowed("album"));
    pub const GENRE: Self = Self(Cow::Borrowed("genre"));
    pub const ALBUMARTIST: Self = Self(Cow::Borrowed("albumartist"));
    pub const DATE: Self = Self(Cow::Borrowed("date"));

    /// The names displayed first, in this order.
    const FIRST: [Self; 6] = [
        Self::TITLE,
        Self::TRACKNUMBER,
        Self::ARTIST,
        Self::ALBUM,
        Self::GENRE,
        Self::ALBUMARTIST,
    ];

    pub fn new(name: &str) -> Self {
        Self(Cow::Owned(name.to_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Ord for TagName {
    fn cmp(&self, other: &Self) -> Ordering {
        let place = |name: &Self| {
            Self::FIRST
                .iter()
                .position(|first| first == name)
                .unwrap_or(Self::FIRST.len())
        };
        (place(self), self.as_str()).cmp(&(place(other), other.as_str()))
    }
}

impl PartialOrd for TagName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A tag's values, in order.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Values(Vec<String>);

impl Deref for Values {
    type Target = [String];

    fn deref(&self) -> &[String] {
        &self.0
    }
}

impl From<Vec<String>> for Values {
    fn from(values: Vec<String>) -> Self {
        Self(values)
    }
}

/// One tag of a track.
#[derive(Clone, Copy)]
pub struct Tag<'a> {
    pub name: &'a TagName,
    pub values: &'a Values,
}

/// A track's text tags, each name once, in display order.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Tags(BTreeMap<TagName, Values>);

impl Tags {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Tag<'_>> {
        self.0.iter().map(|(name, values)| Tag { name, values })
    }

    pub fn get(&self, name: &TagName) -> Option<&Values> {
        self.0.get(name)
    }

    /// Give the tag exactly these values.
    pub fn set(&mut self, name: TagName, values: Values) {
        self.0.insert(name, values);
    }

    /// Give the tag one more value.
    pub fn add(&mut self, name: TagName, value: String) {
        self.0.entry(name).or_default().0.push(value);
    }

    pub fn remove(&mut self, name: &TagName) {
        self.0.remove(name);
    }
}

/// What becomes of one tag.
#[derive(Clone)]
pub enum Change {
    Set { name: TagName, values: Values },
    Delete { name: TagName },
}

/// Changes to a track's tags, made in order.
#[derive(Clone)]
pub struct Changes(Vec<Change>);

impl FromIterator<Change> for Changes {
    fn from_iter<I: IntoIterator<Item = Change>>(changes: I) -> Self {
        Self(changes.into_iter().collect())
    }
}

impl Changes {
    /// The tags of a track that keeps its own but for these changes.
    pub fn merged(&self, into: &Tags) -> Tags {
        let mut tags = into.clone();
        for change in &self.0 {
            match change {
                Change::Set { name, values } => tags.set(name.clone(), values.clone()),
                Change::Delete { name } => tags.remove(name),
            }
        }
        tags
    }

    /// The tags of a track that keeps none of its own: those set, with nothing to delete.
    pub fn replacement(&self) -> Tags {
        let mut tags = Tags::default();
        for change in &self.0 {
            if let Change::Set { name, values } = change {
                tags.set(name.clone(), values.clone());
            }
        }
        tags
    }
}
