use std::fmt;

use url::Url;

/// The size of an artwork in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}

impl fmt::Display for Dimensions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

/// What a finder page calls one artwork link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtworkLabel {
    pub name: String,
    pub dimensions: Option<Dimensions>,
    /// The number of the additional disc the artwork belongs to, if it is not the item's own.
    pub additional_disc: Option<usize>,
}

impl fmt::Display for ArtworkLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(disc) = self.additional_disc {
            write!(f, "Additional Disc {disc} ")?;
        }
        f.write_str(&self.name)?;
        if let Some(dimensions) = self.dimensions {
            write!(f, " {dimensions}")?;
        }
        Ok(())
    }
}

/// How an artwork compares to the others of its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Full,
    /// A smaller rendition of an artwork that is also offered in full.
    Reduced,
}

/// One artwork link offered by a finder page.
#[derive(Clone, Debug)]
pub struct Artwork {
    pub label: ArtworkLabel,
    pub url: Url,
    pub quality: Quality,
}

/// The name of what an artwork belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Title {
    /// An album, playlist, artist or other Apple Music item.
    Music {
        artist: Option<String>,
        title: Option<String>,
    },
    /// A show, box set or movie.
    Tv {
        title: String,
        release_year: Option<u16>,
    },
    /// One season of a show.
    Season { show: String, season: String },
}

impl fmt::Display for Title {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Music {
                artist: Some(artist),
                title: Some(title),
            } => write!(f, "{artist} - {title}"),
            Self::Music {
                artist: Some(name),
                title: None,
            }
            | Self::Music {
                artist: None,
                title: Some(name),
            } => f.write_str(name),
            Self::Music {
                artist: None,
                title: None,
            } => f.write_str("Apple Music"),
            Self::Tv {
                title,
                release_year: Some(year),
            } => write!(f, "{title} ({year})"),
            Self::Tv {
                title,
                release_year: None,
            } => f.write_str(title),
            Self::Season { show, season } => write!(f, "{show} - {season}"),
        }
    }
}

/// Identifies a show whose seasons can be searched for artwork.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShowId(pub String);

impl fmt::Display for ShowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A titled result on a finder page, with the artwork links it offers.
#[derive(Clone, Debug)]
pub struct ArtworkResult {
    pub title: Title,
    pub artworks: Vec<Artwork>,
    pub apple_url: Option<String>,
    pub show_id: Option<ShowId>,
    /// What else the page tells about the result, such as an album's tracks, line by line.
    pub details: Vec<String>,
}
