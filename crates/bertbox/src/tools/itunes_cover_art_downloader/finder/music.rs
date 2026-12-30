//! The replies of the Apple Music artwork finder.

use serde::de::Error;
use serde::{Deserialize, Deserializer};
use url::Url;

use crate::tools::itunes_cover_art_downloader::finder::artwork::{
    Artwork, ArtworkLabel, ArtworkResult, Dimensions, Quality, Title,
};

/// A link the finder leaves out, null or empty when it has none.
#[derive(Default)]
struct Link(Option<Url>);

impl<'de> Deserialize<'de> for Link {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .filter(|url| !url.is_empty())
            .map(|url| Url::parse(&url).map_err(D::Error::custom))
            .transpose()
            .map(Self)
    }
}

#[derive(Deserialize)]
pub struct Albums {
    pub albums: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Images {
    #[serde(default)]
    artwork600: Link,
    #[serde(default)]
    artwork1000: Link,
    #[serde(default)]
    large: Link,
    #[serde(default)]
    png: Link,
    #[serde(default)]
    banner: Link,
    width: Option<u32>,
    height: Option<u32>,
}

impl Images {
    fn into_artworks(self, additional_disc: Option<usize>) -> impl Iterator<Item = Artwork> {
        let dimensions = self
            .width
            .zip(self.height)
            .filter(|&(width, height)| width > 0 && height > 0)
            .map(|(width, height)| Dimensions { width, height });
        [
            ("600px", None, self.artwork600.0, Quality::Reduced),
            ("1000px", None, self.artwork1000.0, Quality::Reduced),
            ("High Resolution", dimensions, self.large.0, Quality::Full),
            ("High Resolution PNG", None, self.png.0, Quality::Full),
            ("Banner Image", None, self.banner.0, Quality::Full),
        ]
        .into_iter()
        .filter_map(move |(name, dimensions, url, quality)| {
            Some(Artwork {
                label: ArtworkLabel {
                    name: name.to_owned(),
                    dimensions,
                    additional_disc,
                },
                url: url?,
                quality,
            })
        })
    }
}

#[derive(Deserialize)]
struct Track {
    #[serde(rename = "trackNumber")]
    number: Option<u32>,
    #[serde(rename = "discNumber")]
    disc: Option<u32>,
    name: String,
    duration: Option<String>,
    #[serde(rename = "audioVariants")]
    audio_variants: Option<Vec<String>>,
}

/// What an Apple Music URL leads to.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Albums,
    Artists,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub struct Item {
    #[serde(rename = "type")]
    pub kind: Option<ItemKind>,
    pub url: Option<String>,
    artist: Option<String>,
    title: Option<String>,
    #[serde(flatten)]
    images: Images,
    discs: Option<Vec<Images>>,
    tracks: Option<Vec<Track>>,
    genres: Option<Vec<String>>,
    metadata: Option<String>,
}

impl From<Item> for ArtworkResult {
    fn from(item: Item) -> Self {
        let mut artworks: Vec<Artwork> = item.images.into_artworks(None).collect();
        for (index, disc) in item.discs.into_iter().flatten().enumerate() {
            artworks.extend(disc.into_artworks(Some(index + 1)));
        }

        let mut details: Vec<String> = item
            .tracks
            .into_iter()
            .flatten()
            .map(|track| {
                format!(
                    "{}-{:02} {} [{}] {}",
                    track.disc.unwrap_or(1),
                    track.number.unwrap_or(0),
                    track.name,
                    track.duration.as_deref().unwrap_or("?"),
                    track.audio_variants.unwrap_or_default().join(", ")
                )
            })
            .collect();
        let mut genres: Vec<String> = Vec::new();
        for genre in item.genres.into_iter().flatten() {
            if !genres.contains(&genre) {
                genres.push(genre);
            }
        }
        if !genres.is_empty() {
            details.push(format!("Genres: {}", genres.join(", ")));
        }
        if let Some(metadata) = item.metadata {
            details.extend(metadata.lines().map(str::to_owned));
        }

        Self {
            title: Title::Music {
                artist: item.artist.filter(|artist| !artist.is_empty()),
                title: item.title.filter(|title| !title.is_empty()),
            },
            artworks,
            apple_url: item.url,
            show_id: None,
            details,
        }
    }
}

/// The animated artwork of an album.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Animation {
    #[serde(default)]
    animated_url: Link,
    #[serde(default)]
    animated_url1080: Link,
}

impl Animation {
    pub fn into_artworks(self) -> impl Iterator<Item = Artwork> {
        let hd_quality = if self.animated_url.0.is_some() {
            Quality::Reduced
        } else {
            Quality::Full
        };
        [
            ("Animated Artwork", self.animated_url.0, Quality::Full),
            (
                "Animated Artwork 1080p",
                self.animated_url1080.0,
                hd_quality,
            ),
        ]
        .into_iter()
        .filter_map(|(name, url, quality)| {
            Some(Artwork {
                label: ArtworkLabel {
                    name: name.to_owned(),
                    dimensions: None,
                    additional_disc: None,
                },
                url: url?,
                quality,
            })
        })
    }
}

#[derive(Deserialize)]
struct Logo {
    url: Url,
    width: u32,
    height: u32,
}

#[derive(Deserialize)]
pub struct ArtistLogo {
    logo: Option<Logo>,
}

impl ArtistLogo {
    pub fn into_artwork(self) -> Option<Artwork> {
        self.logo.map(|logo| Artwork {
            label: ArtworkLabel {
                name: "Artist Logo".to_owned(),
                dimensions: Some(Dimensions {
                    width: logo.width,
                    height: logo.height,
                }),
                additional_disc: None,
            },
            url: logo.url,
            quality: Quality::Full,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_null_and_empty_links_offer_no_artwork() {
        for reply in [
            "{}",
            r#"{"animatedUrl": null}"#,
            r#"{"animatedUrl": "", "animatedUrl1080": ""}"#,
        ] {
            let animation: Animation = serde_json::from_str(reply).unwrap();
            assert_eq!(animation.into_artworks().count(), 0, "{reply}");
        }
    }
}
