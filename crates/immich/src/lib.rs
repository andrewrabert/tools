//! A blocking client for the Immich asset and library API.

use std::collections::HashSet;
use std::num::ParseIntError;

use bertbox_http::{BaseUrl, Reply, json_body, sensitive_header};
use reqwest::Url;
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::header::{HeaderMap, HeaderName};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;

const PAGE_SIZE: u32 = 1000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Http(#[from] bertbox_http::Error),
    #[error("parsing the next page {page:?}")]
    NextPage {
        page: String,
        #[source]
        source: ParseIntError,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    pub original_path: String,
    pub is_offline: bool,
}

#[derive(Deserialize)]
pub struct Library {
    pub id: String,
}

#[derive(Deserialize)]
struct Search {
    assets: SearchPage,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPage {
    items: Vec<Asset>,
    next_page: Option<String>,
}

pub struct Api {
    client: Client,
    base: BaseUrl,
}

impl Api {
    /// A client that authenticates to the server at `base` with `api_key`.
    ///
    /// # Errors
    /// Returns an error if the base URL or authentication header is invalid,
    /// or if TLS roots or the HTTP client cannot be initialized.
    pub fn new(base: Url, api_key: &str) -> Result<Self, Error> {
        let base = BaseUrl::new(base, &["api"])?;
        let key = sensitive_header("the api key", api_key)?;
        let client = bertbox_http::client_builder()?
            .default_headers(HeaderMap::from_iter([(
                HeaderName::from_static("x-api-key"),
                key,
            )]))
            .build()
            .map_err(bertbox_http::Error::Client)?;
        Ok(Self { client, base })
    }

    /// Lists every trashed asset once, in the order the server returns them.
    ///
    /// # Errors
    /// Returns an error if a request fails or the response or next page number is invalid.
    pub fn trash_assets(&self) -> Result<Vec<Asset>, Error> {
        let mut seen = HashSet::new();
        let mut assets = Vec::new();
        let mut page = Some(1u32);
        while let Some(number) = page {
            let body = json!({
                "trashedAfter": "2000-01-01T00:00:00.000Z",
                "size": PAGE_SIZE,
                "page": number,
            });
            let request = json_body(self.client.post(self.url(&["search", "metadata"])), &body)?;
            let search: Search = self.json(request)?;
            assets.extend(
                search
                    .assets
                    .items
                    .into_iter()
                    .filter(|asset| seen.insert(asset.id.clone())),
            );
            page = search
                .assets
                .next_page
                .map(|next| {
                    next.parse()
                        .map_err(|source| Error::NextPage { page: next, source })
                })
                .transpose()?;
        }
        Ok(assets)
    }

    ///
    /// # Errors
    /// Returns an error if the request fails or the service returns an unsuccessful status or invalid response.
    pub fn delete_assets(&self, ids: &[&str]) -> Result<(), Error> {
        let body = json!({ "force": true, "ids": ids });
        self.send(json_body(self.client.delete(self.url(&["assets"])), &body)?)
    }

    ///
    /// # Errors
    /// Returns an error if the request fails or the service returns an unsuccessful status or invalid response.
    pub fn restore_assets(&self, ids: &[&str]) -> Result<(), Error> {
        let body = json!({ "ids": ids });
        let url = self.url(&["trash", "restore", "assets"]);
        self.send(json_body(self.client.post(url), &body)?)
    }

    ///
    /// # Errors
    /// Returns an error if the request fails or the service returns an unsuccessful status or invalid response.
    pub fn libraries(&self) -> Result<Vec<Library>, Error> {
        self.json(self.client.get(self.url(&["libraries"])))
    }

    ///
    /// # Errors
    /// Returns an error if the request fails or the service returns an unsuccessful status or invalid response.
    pub fn scan_library(&self, id: &str) -> Result<(), Error> {
        self.send(self.client.post(self.url(&["libraries", id, "scan"])))
    }

    fn url(&self, segments: &[&str]) -> Url {
        self.base.join(segments.iter().copied())
    }

    /// Sends a request, failing on a non-success status.
    fn fetch(&self, request: RequestBuilder) -> Result<Reply, Error> {
        Ok(bertbox_http::fetch(&self.client, request)?.into_success()?)
    }

    fn send(&self, request: RequestBuilder) -> Result<(), Error> {
        self.fetch(request).map(drop)
    }

    fn json<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, Error> {
        Ok(self.fetch(request)?.json()?)
    }
}
