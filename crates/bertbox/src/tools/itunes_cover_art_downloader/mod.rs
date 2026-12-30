mod cli;
mod finder;
mod saved_artwork;

use std::io::{self, Write};
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::error::ErrorKind;
use url::Url;

use crate::tools::Tool;
pub use crate::tools::itunes_cover_art_downloader::cli::ItunesCoverArtDownloader;
use crate::tools::itunes_cover_art_downloader::cli::Kind;
use crate::tools::itunes_cover_art_downloader::finder::{
    Api, ArtworkResult, Quality, Region, ShowId, TvMedia,
};

impl Tool for ItunesCoverArtDownloader {
    const ABOUT: &'static str = "Save Apple Music and Apple TV artwork found through bendodson.com";

    fn run(self) -> Result<ExitCode> {
        run(self)?;
        Ok(ExitCode::SUCCESS)
    }
}

fn run(args: ItunesCoverArtDownloader) -> Result<()> {
    let api = Api::new()?;
    let region = Region {
        storefront: args.storefront,
        locale: args.locale,
    };
    let results = find(&api, args.kind, args.query.join(" "), &region)?;
    if results.is_empty() {
        bail!("no artwork found");
    }

    let mut stdout = io::stdout().lock();
    for result in results {
        writeln!(stdout, "{}", result.title)?;
        if let Some(url) = &result.apple_url {
            writeln!(stdout, "  Apple: {url}")?;
        }
        if let Some(show) = &result.show_id {
            writeln!(stdout, "  Show ID: {show}")?;
        }
        for artwork in &result.artworks {
            writeln!(stdout, "  {}: {}", artwork.label, artwork.url)?;
            if !args.dry_run && artwork.quality == Quality::Full {
                let path = saved_artwork::save(&api, &result.title, artwork)?;
                writeln!(stdout, "    Saved: {}", path.display())?;
            }
        }
        for detail in &result.details {
            writeln!(stdout, "  {detail}")?;
        }
    }
    stdout.flush()?;
    Ok(())
}

fn find(api: &Api, kind: Kind, query: String, region: &Region) -> Result<Vec<ArtworkResult>> {
    let media = match kind {
        Kind::Music => {
            let url = if query.starts_with("https://") || query.starts_with("http://") {
                query.clone()
            } else if query.starts_with("music.apple.com/") || query.starts_with("www.") {
                format!("https://{query}")
            } else {
                return api.search_music(&query, region.storefront);
            };
            let url = Url::parse(&url).map_err(|error| {
                clap::Error::raw(
                    ErrorKind::ValueValidation,
                    format!("invalid Apple Music URL {query:?}: {error}"),
                )
            })?;
            let result = api.music_at(&url)?;
            return Ok(if result.artworks.is_empty() {
                Vec::new()
            } else {
                vec![result]
            });
        }
        Kind::Season => return api.seasons(&ShowId(query), region),
        Kind::Show => TvMedia::Show,
        Kind::BoxSet => TvMedia::BoxSet,
        Kind::Movie => TvMedia::Movie,
    };
    api.search_tv(&query, media, region)
}
