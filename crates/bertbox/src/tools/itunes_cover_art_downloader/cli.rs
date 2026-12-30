use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Args as ClapArgs, ValueEnum};

use crate::tools::itunes_cover_art_downloader::finder::Storefront;

/// What kind of artwork to find.
#[derive(Clone, Copy, ValueEnum)]
pub enum Kind {
    /// Albums by title or artist, or whatever an Apple Music URL leads to
    Music,
    /// Shows by title
    Show,
    /// Box sets by title
    #[value(name = "boxset")]
    BoxSet,
    /// Movies by title
    Movie,
    /// Every season of a show, by the Show ID a show search prints
    Season,
}

#[derive(ClapArgs)]
#[command(
    about = <Self as crate::tools::Tool>::ABOUT,
    long_about = "Save Apple Music and Apple TV artwork found through bendodson.com\n\n\
        Artwork is saved in the current directory at full quality, named after its title. \
        Existing files are never overwritten."
)]
pub struct ItunesCoverArtDownloader {
    #[arg(
        required = true,
        value_name = "QUERY",
        help = "title, album or artist; an Apple Music URL for music; a Show ID for season"
    )]
    pub query: Vec<String>,
    #[arg(short = 't', long = "type", help = "kind of artwork to find")]
    pub kind: Kind,
    #[arg(short = 'n', long, help = "list the artwork without saving it")]
    pub dry_run: bool,
    #[arg(
        long,
        default_value = "us",
        ignore_case = true,
        value_parser = PossibleValuesParser::new(Storefront::all().map(Storefront::code))
            .try_map(|code| code.parse::<Storefront>()),
        help = "two-letter region"
    )]
    pub storefront: Storefront,
    #[arg(long, default_value = "en-US", help = "Apple TV artwork language")]
    pub locale: String,
}
