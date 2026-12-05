//! The verified dumps of redump.org, indexed by the SHA-1 of their files.
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result};
use bertbox_redump::{Api, System};

use crate::atomic_write;
use crate::dirs;
use crate::tools::redump_verifier::dump;

/// The directory under the cache directory that holds each system's datfile archive.
const CACHE_DIR: &str = "redump";

/// Which datfile archives to download, rather than read from the cache.
#[derive(Clone, Copy)]
pub enum Refresh {
    /// Only those not cached yet.
    Missing,
    /// Every one.
    All,
}

/// The verified dump a set of files matches.
pub struct Match {
    pub system: System,
    pub name: String,
}

/// Verified dumps by the SHA-1 of their dump files, in the order of the files' names.
pub struct Database(HashMap<Vec<String>, Match>);

impl Database {
    /// Reads every system's datfile archive from the cache, downloading those `refresh` names.
    pub fn load(refresh: Refresh) -> Result<Self> {
        let dir = dirs::cache()?.join(CACHE_DIR);
        let mut api = None;
        let mut index = HashMap::new();
        for system in System::ALL {
            let path = dir.join(format!("{}.zip", system.slug()));
            let cached = match refresh {
                Refresh::Missing => read_if_exists(&path)?,
                Refresh::All => None,
            };
            let games = match cached {
                Some(archive) => bertbox_redump::parse_archive(system, &archive)
                    .with_context(|| format!("reading {}", path.display()))?,
                None => {
                    let api = match &mut api {
                        Some(api) => api,
                        None => api.insert(Api::new()?),
                    };
                    download(api, system, &path)?
                }
            };
            for game in games {
                let mut roms: Vec<_> = game
                    .roms
                    .into_iter()
                    .filter(|rom| dump::is_dump_file(&rom.name))
                    .collect();
                if roms.is_empty() {
                    continue;
                }
                roms.sort_by(|a, b| a.name.cmp(&b.name));
                let sha1 = roms
                    .into_iter()
                    .map(|rom| rom.sha1.to_lowercase())
                    .collect();
                let name = game.name;
                index.insert(sha1, Match { system, name });
            }
        }
        Ok(Self(index))
    }

    /// The verified dump whose files have these SHA-1s, in the order of their names.
    pub fn find(&self, sha1: &[String]) -> Option<&Match> {
        self.0.get(sha1)
    }
}

/// Downloads the datfile archive of `system` and caches it at `path` once it parses.
fn download(api: &Api, system: System, path: &Path) -> Result<Vec<bertbox_redump::Game>> {
    eprintln!("Downloading the {system} datfile");
    let archive = api
        .datfile_archive(system)
        .with_context(|| format!("downloading the datfile of {system}"))?;
    let games = bertbox_redump::parse_archive(system, &archive)
        .with_context(|| format!("reading the downloaded datfile of {system}"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let temp = atomic_write::sibling(".redump-", path)?;
    fs::write(&temp, &archive).with_context(|| format!("writing {}", temp.display()))?;
    atomic_write::replace(temp, path)?;
    Ok(games)
}

fn read_if_exists(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}
