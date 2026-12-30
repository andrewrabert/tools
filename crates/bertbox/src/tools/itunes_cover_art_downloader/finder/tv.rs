//! The replies of the Apple TV shows and movies artwork finder.

use serde::Deserialize;
use url::Url;

use crate::tools::itunes_cover_art_downloader::finder::artwork::{
    Artwork, ArtworkLabel, ArtworkResult, Dimensions, Quality, ShowId, Title,
};

#[derive(Deserialize)]
struct Image {
    name: Option<String>,
    url: Url,
    width: u32,
    height: u32,
}

impl From<Image> for Artwork {
    fn from(image: Image) -> Self {
        Self {
            label: ArtworkLabel {
                name: image
                    .name
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| "Portrait".to_owned()),
                dimensions: Some(Dimensions {
                    width: image.width,
                    height: image.height,
                }),
                additional_disc: None,
            },
            url: image.url,
            quality: Quality::Full,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoundTitle {
    id: String,
    title: String,
    apple_url: Option<String>,
    release_year: Option<u16>,
    /// The title's own artwork, which stands in when `artwork` lists none.
    #[serde(flatten)]
    image: Image,
    artwork: Option<Vec<Image>>,
    #[serde(default)]
    can_fetch_seasons: bool,
}

#[derive(Deserialize)]
pub struct Titles {
    artwork: Vec<FoundTitle>,
}

impl Titles {
    pub fn into_results(self) -> Vec<ArtworkResult> {
        self.artwork
            .into_iter()
            .map(|found| ArtworkResult {
                title: Title::Tv {
                    title: found.title,
                    release_year: found.release_year.filter(|&year| year != 0),
                },
                artworks: found
                    .artwork
                    .filter(|images| !images.is_empty())
                    .unwrap_or_else(|| vec![found.image])
                    .into_iter()
                    .map(Artwork::from)
                    .collect(),
                apple_url: found.apple_url,
                show_id: found.can_fetch_seasons.then_some(ShowId(found.id)),
                details: Vec::new(),
            })
            .collect()
    }
}

#[derive(Deserialize)]
struct Show {
    title: String,
}

#[derive(Deserialize)]
struct Season {
    title: String,
    url: Option<String>,
    artwork: Vec<Image>,
}

#[derive(Deserialize)]
pub struct Seasons {
    show: Show,
    seasons: Vec<Season>,
}

impl Seasons {
    pub fn into_results(self) -> Vec<ArtworkResult> {
        let show = self.show.title;
        self.seasons
            .into_iter()
            .map(|season| ArtworkResult {
                title: Title::Season {
                    show: show.clone(),
                    season: season.title,
                },
                artworks: season.artwork.into_iter().map(Artwork::from).collect(),
                apple_url: season.url,
                show_id: None,
                details: Vec::new(),
            })
            .collect()
    }
}
