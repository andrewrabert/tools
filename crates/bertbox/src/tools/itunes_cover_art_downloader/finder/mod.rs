//! Searching Ben Dodson's Apple artwork finders.
//!
//! <https://bendodson.com/projects/apple-music-artwork-finder/>
//! <https://bendodson.com/projects/apple-tv-movies-artwork-finder/>

pub mod artwork;
mod music;
mod region;
mod tv;

use std::time::Duration;

use anyhow::{Context, Result, bail};
use bertbox_http::{BaseUrl, Download, json_body};
use reqwest::StatusCode;
use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderValue, ORIGIN};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use url::Url;

pub use crate::tools::itunes_cover_art_downloader::finder::artwork::{
    Artwork, ArtworkResult, Quality, ShowId, Title,
};
use crate::tools::itunes_cover_art_downloader::finder::music::{
    Albums, Animation, ArtistLogo, Item, ItemKind,
};
pub use crate::tools::itunes_cover_art_downloader::finder::region::{Region, Storefront};
use crate::tools::itunes_cover_art_downloader::finder::tv::{Seasons, Titles};

const ENDPOINT: &str = "https://api.bendodson.com/v1/artwork";
const PAGE_ORIGIN: HeaderValue = HeaderValue::from_static("https://bendodson.com");
const TIMEOUT: Duration = Duration::from_mins(1);
/// How long the finder pages themselves wait for a box set search.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(30);

/// A kind of Apple TV title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TvMedia {
    Show,
    BoxSet,
    Movie,
}

#[derive(Deserialize)]
struct Answer<T> {
    data: Option<T>,
    error: Option<String>,
}

pub struct Api {
    client: Client,
    base: BaseUrl,
}

impl Api {
    /// A client for the API both finder pages send their searches to.
    pub fn new() -> Result<Self> {
        let client = bertbox_http::client_builder()?
            .default_headers(HeaderMap::from_iter([(ORIGIN, PAGE_ORIGIN)]))
            .timeout(TIMEOUT)
            .build()
            .map_err(bertbox_http::Error::Client)?;
        let endpoint = Url::parse(ENDPOINT).expect("the endpoint is a valid url");
        Ok(Self {
            client,
            base: BaseUrl::new(endpoint, &[])?,
        })
    }

    /// The artwork of the albums that match `query`.
    pub fn search_music(&self, query: &str, storefront: Storefront) -> Result<Vec<ArtworkResult>> {
        let search = json!({ "query": query, "storefront": storefront.code() });
        let found: Albums = self.search("apple-music/search", &search)?;
        Ok(found.albums.into_iter().map(ArtworkResult::from).collect())
    }

    /// The artwork of the Apple Music item at `url`, with an album's animated artwork and an
    /// artist's logo.
    pub fn music_at(&self, url: &Url) -> Result<ArtworkResult> {
        let item: Item = self.search("apple-music/lookup", &json!({ "url": url }))?;
        let kind = item.kind;
        let mut result = ArtworkResult::from(item);
        match kind {
            Some(ItemKind::Albums) => {
                let animation: Animation =
                    self.search("apple-music/animation", &json!({ "url": url }))?;
                result.artworks.extend(animation.into_artworks());
            }
            Some(ItemKind::Artists) => {
                let artist = result.apple_url.as_deref().unwrap_or(url.as_str());
                let logo: ArtistLogo =
                    self.search("apple-music/artist-logo", &json!({ "url": artist }))?;
                result.artworks.extend(logo.into_artwork());
            }
            Some(ItemKind::Other) | None => {}
        }
        Ok(result)
    }

    /// The artwork of the Apple TV titles that match `query`.
    pub fn search_tv(
        &self,
        query: &str,
        media: TvMedia,
        region: &Region,
    ) -> Result<Vec<ArtworkResult>> {
        let media = match media {
            TvMedia::Show => "show",
            TvMedia::BoxSet => "boxset",
            TvMedia::Movie => "movie",
        };
        let search = json!({
            "query": query,
            "type": media,
            "storefront": region.storefront.code(),
            "locale": region.locale,
        });
        let found: Titles = self.search("apple-tv/search", &search)?;
        Ok(found.into_results())
    }

    /// The artwork of every season of a show.
    pub fn seasons(&self, show: &ShowId, region: &Region) -> Result<Vec<ArtworkResult>> {
        let search = json!({
            "showId": show.0,
            "title": "",
            "storefront": region.storefront.code(),
            "locale": region.locale,
        });
        let found: Seasons = self.search("apple-tv/seasons", &search)?;
        Ok(found.into_results())
    }

    /// The image or video of `artwork`, not read yet.
    pub fn download(&self, artwork: &Artwork) -> Result<Download> {
        Ok(bertbox_http::download(&self.client, artwork.url.clone())?)
    }

    fn search<T: DeserializeOwned>(&self, operation: &'static str, search: &Value) -> Result<T> {
        let request = self
            .client
            .post(self.base.join(operation.split('/')))
            .timeout(SEARCH_TIMEOUT);
        let reply = bertbox_http::fetch(&self.client, json_body(request, search)?)?;
        if reply.status == StatusCode::TOO_MANY_REQUESTS {
            bail!("the artwork finder's rate limit is reached, wait before trying again");
        }
        let answer: Answer<T> = match reply.json() {
            Ok(answer) => answer,
            Err(undecodable) => {
                reply.into_success()?;
                return Err(undecodable.into());
            }
        };
        match answer {
            Answer {
                error: Some(message),
                ..
            } if !message.is_empty() => bail!("the artwork finder refused the search: {message}"),
            Answer { data, .. } => data
                .with_context(|| format!("the artwork finder sent an empty reply to {operation}")),
        }
    }
}
