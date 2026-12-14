use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::archive::listing::{Contents, Entry};
use crate::archive::password::Password;
use crate::archive::process;
use crate::archive::reader::{Reader, Request};
use crate::archive::{Error, Overwrite, Result};

const RESOURCE_FORK_SUFFIX: &str = ".rsrc";

/// The output of `lsar -json`.
#[derive(Deserialize)]
struct Listing {
    #[serde(rename = "lsarContents")]
    contents: Option<Vec<Item>>,
    #[serde(rename = "lsarProperties", default)]
    properties: Properties,
}

#[derive(Deserialize)]
struct Item {
    #[serde(rename = "XADFileName")]
    name: String,
    #[serde(rename = "XADIsResourceFork", default)]
    is_resource_fork: i64,
}

#[derive(Default, Deserialize)]
struct Properties {
    #[serde(rename = "XADVolumes")]
    volumes: Option<Vec<PathBuf>>,
}

fn lsar(archive: &Path) -> Result<Listing> {
    let output = process::capture(Command::new("lsar").args(["-json", "--"]).arg(archive))?;
    serde_json::from_slice(&output).map_err(Error::LsarOutput)
}

#[derive(Debug)]
pub struct Unarchiver;

impl Reader for Unarchiver {
    fn check(&self) -> Result<()> {
        process::require("lsar")?;
        process::require("unar")
    }

    fn contents(&self, archive: &Path) -> Result<Contents> {
        let items = lsar(archive)?.contents.ok_or(Error::LsarNoContents)?;
        let mut contents = Contents::default();
        for item in items {
            let mut name = item.name;
            if item.is_resource_fork != 0 {
                name.push_str(RESOURCE_FORK_SUFFIX);
            }
            if contents
                .insert(name.clone().into_bytes(), Entry::default())
                .is_some()
            {
                return Err(Error::LsarDuplicate { name });
            }
        }
        Ok(contents)
    }

    fn volumes(&self, archive: &Path, password: Option<&Password>) -> Result<Vec<PathBuf>> {
        if password.is_some() {
            return Err(Error::PasswordUnsupported);
        }
        lsar(archive)?
            .properties
            .volumes
            .ok_or(Error::LsarNoVolumes)
    }

    fn extract(&self, request: &Request) -> Result<()> {
        request.without_password()?;
        request.every_member()?;
        let mut command = Command::new("unar");
        command
            .args(["-quiet", "-output-directory"])
            .arg(request.directory()?);
        if matches!(request.overwrite, Overwrite::Replace) {
            command.arg("-force-overwrite");
        }
        process::capture(command.arg("--").arg(request.archive).stdin(Stdio::null()))?;
        Ok(())
    }
}
