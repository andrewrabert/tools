use std::collections::BTreeMap;
use std::fs::Metadata;

use anyhow::Result;
use serde::Serialize;

use crate::tools::file_hash_recorder::hash::Hashes;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Stamp {
    pub mtime: f64,
    pub size: u64,
}

impl TryFrom<&Metadata> for Stamp {
    type Error = anyhow::Error;

    fn try_from(metadata: &Metadata) -> Result<Self> {
        Ok(Stamp {
            mtime: jiff::Timestamp::try_from(metadata.modified()?)?
                .as_duration()
                .as_secs_f64(),
            size: metadata.len(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ContentKey {
    size: u64,
    hashes: Hashes,
}

#[derive(Clone, Debug, Serialize)]
pub struct Fingerprint {
    #[serde(flatten)]
    pub stamp: Stamp,
    #[serde(flatten)]
    pub hashes: Hashes,
}

impl Fingerprint {
    pub fn content_key(&self) -> ContentKey {
        ContentKey {
            size: self.stamp.size,
            hashes: self.hashes.clone(),
        }
    }
}

pub type ArchiveContents = BTreeMap<String, Fingerprint>;

#[derive(Clone, Debug, Serialize)]
pub struct FileRecord {
    #[serde(flatten)]
    pub fingerprint: Fingerprint,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub archive_contents: ArchiveContents,
}
