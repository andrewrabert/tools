//! A blocking client for the datfiles of redump.org, the database of verified disc dumps.

use std::io::{self, BufReader, Cursor, Read};
use std::time::Duration;

use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use reqwest::Url;
use reqwest::blocking::Client;
use zip::ZipArchive;

const ENDPOINT: &str = "http://redump.org/datfile/";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Http(#[from] bertbox_http::Error),
    #[error("reading the datfile of {system} from {url}")]
    Read {
        system: System,
        url: Box<Url>,
        #[source]
        source: io::Error,
    },
    #[error("the datfile archive of {system} is not a valid zip")]
    Zip {
        system: System,
        #[source]
        source: zip::result::ZipError,
    },
    #[error("the datfile archive of {system} holds {count} files, not one")]
    Members { system: System, count: usize },
    #[error("the datfile of {system} is not valid xml")]
    Xml {
        system: System,
        #[source]
        source: quick_xml::Error,
    },
    #[error("a {element} in the datfile of {system} has no valid {attribute} attribute")]
    Attribute {
        system: System,
        element: &'static str,
        attribute: &'static str,
    },
}

/// A system redump.org publishes a datfile for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum System {
    /// CD-i
    Cdi,
    /// Dreamcast
    Dc,
    /// `GameCube`
    Gc,
    /// Macintosh
    Mac,
    /// SEGA Mega CD
    Mcd,
    /// Palm OS
    Palm,
    /// PC
    Pc,
    /// `PlayStation` 2
    Ps2,
    /// `PlayStation` 3
    Ps3,
    /// `PlayStation` Portable
    Psp,
    /// `PlayStation`
    Psx,
    /// SEGA Saturn
    Ss,
    /// Wii
    Wii,
    /// Xbox
    Xbox,
    /// Xbox 360
    Xbox360,
}

impl System {
    pub const ALL: [Self; 15] = [
        Self::Cdi,
        Self::Dc,
        Self::Gc,
        Self::Mac,
        Self::Mcd,
        Self::Palm,
        Self::Pc,
        Self::Ps2,
        Self::Ps3,
        Self::Psp,
        Self::Psx,
        Self::Ss,
        Self::Wii,
        Self::Xbox,
        Self::Xbox360,
    ];

    /// The name redump.org gives the system in its URLs.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Cdi => "cdi",
            Self::Dc => "dc",
            Self::Gc => "gc",
            Self::Mac => "mac",
            Self::Mcd => "mcd",
            Self::Palm => "palm",
            Self::Pc => "pc",
            Self::Ps2 => "ps2",
            Self::Ps3 => "ps3",
            Self::Psp => "psp",
            Self::Psx => "psx",
            Self::Ss => "ss",
            Self::Wii => "wii",
            Self::Xbox => "xbox",
            Self::Xbox360 => "xbox360",
        }
    }
}

impl std::fmt::Display for System {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.slug())
    }
}

/// A verified dump: one game, or one disc of a game.
#[derive(Clone, Debug)]
pub struct Game {
    pub name: String,
    pub roms: Vec<Rom>,
}

/// One file of a verified dump.
#[derive(Clone, Debug)]
pub struct Rom {
    pub name: String,
    pub sha1: String,
}

pub struct Api {
    client: Client,
    endpoint: Url,
}

impl Api {
    /// A client for redump.org.
    ///
    /// # Errors
    /// Returns an error if TLS roots cannot be loaded or the HTTP client cannot be built.
    ///
    /// # Panics
    /// Panics if a built-in endpoint is not a valid URL.
    pub fn new() -> Result<Self, Error> {
        let client = bertbox_http::client_builder()?
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(bertbox_http::Error::Client)?;
        Ok(Self {
            client,
            endpoint: Url::parse(ENDPOINT).expect("the endpoint is a valid url"),
        })
    }

    /// The zip archive redump.org publishes the datfile of `system` in, as downloaded.
    ///
    /// # Errors
    /// Returns an error if the download fails or its body cannot be read.
    ///
    /// # Panics
    /// Panics if a built-in system slug cannot be joined to the endpoint URL.
    pub fn datfile_archive(&self, system: System) -> Result<Vec<u8>, Error> {
        let url = self
            .endpoint
            .join(system.slug())
            .expect("a system slug is a valid url path");
        let mut download = bertbox_http::download(&self.client, url)?;
        let mut body = Vec::new();
        download
            .read_to_end(&mut body)
            .map_err(|source| Error::Read {
                system,
                url: Box::new(download.url().clone()),
                source,
            })?;
        Ok(body)
    }
}

/// Every verified dump in a datfile archive of `system`, as `Api::datfile_archive` returns it.
///
/// # Errors
/// Returns an error if the ZIP cannot be read, does not contain exactly one file,
/// or contains invalid XML or missing or invalid game and ROM attributes.
pub fn parse_archive(system: System, archive: &[u8]) -> Result<Vec<Game>, Error> {
    let zip_error = |source| Error::Zip { system, source };
    let mut archive = ZipArchive::new(Cursor::new(archive)).map_err(zip_error)?;
    if archive.len() != 1 {
        return Err(Error::Members {
            system,
            count: archive.len(),
        });
    }
    let member = archive.by_index(0).map_err(zip_error)?;
    let xml_error = |source| Error::Xml { system, source };
    let mut reader = quick_xml::Reader::from_reader(BufReader::new(member));
    let mut buffer = Vec::new();
    let mut games = Vec::new();
    let mut game: Option<Game> = None;
    loop {
        match reader.read_event_into(&mut buffer).map_err(xml_error)? {
            Event::Start(element) if element.name().0 == "game" => {
                game = Some(Game {
                    name: attribute(system, &element, "game", "name")?,
                    roms: Vec::new(),
                });
            }
            Event::End(element) if element.name().0 == "game" => {
                games.extend(game.take());
            }
            Event::Start(element) | Event::Empty(element) if element.name().0 == "rom" => {
                if let Some(game) = game.as_mut() {
                    game.roms.push(Rom {
                        name: attribute(system, &element, "rom", "name")?,
                        sha1: attribute(system, &element, "rom", "sha1")?,
                    });
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(games)
}

fn attribute(
    system: System,
    element: &BytesStart,
    element_name: &'static str,
    attribute: &'static str,
) -> Result<String, Error> {
    let missing = || Error::Attribute {
        system,
        element: element_name,
        attribute,
    };
    let value = element
        .try_get_attribute(attribute)
        .map_err(|_| missing())?
        .ok_or_else(missing)?;
    value
        .normalized_value(XmlVersion::Implicit1_0)
        .map(std::borrow::Cow::into_owned)
        .map_err(|_| missing())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_games_and_their_roms() {
        let xml = br#"<?xml version="1.0"?>
<datafile>
  <header><name>Sony - PlayStation</name></header>
  <game name="Ape Escape (USA)">
    <category>Games</category>
    <rom name="Ape Escape (USA).cue" size="1" crc="0" md5="0" sha1="aa"/>
    <rom name="Ape Escape (USA) (Track 1).bin" size="1" crc="0" md5="0" sha1="bb"/>
  </game>
  <game name="Tom &amp; Jerry (USA)">
    <rom name="Tom &amp; Jerry (USA).bin" size="1" crc="0" md5="0" sha1="cc"/>
  </game>
</datafile>"#;
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        archive
            .start_file(
                "psx.dat",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        std::io::Write::write_all(&mut archive, xml).unwrap();
        let archive = archive.finish().unwrap().into_inner();
        let games = parse_archive(System::Psx, &archive).unwrap();
        let summary: Vec<(&str, Vec<(&str, &str)>)> = games
            .iter()
            .map(|game| {
                (
                    game.name.as_str(),
                    game.roms
                        .iter()
                        .map(|rom| (rom.name.as_str(), rom.sha1.as_str()))
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "Ape Escape (USA)",
                    vec![
                        ("Ape Escape (USA).cue", "aa"),
                        ("Ape Escape (USA) (Track 1).bin", "bb")
                    ]
                ),
                ("Tom & Jerry (USA)", vec![("Tom & Jerry (USA).bin", "cc")]),
            ]
        );
    }
}
