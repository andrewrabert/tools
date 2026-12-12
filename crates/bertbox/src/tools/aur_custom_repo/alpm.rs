//! Reading pacman repository databases and package files with the ALPM project's parsers.
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use alpm_pkginfo::PackageInfo;
use alpm_repo_db::desc::{RepoDescFile, RepoDescFileV2};
use alpm_types::{EntryName, FullVersion, RelationOrSoname, SonameV1};
use anyhow::{Context, Result, anyhow};

use crate::tools::aur_custom_repo::log::warning;

/// Where pacman keeps its copies of the sync databases.
const SYNC_DIR: &str = "/var/lib/pacman/sync";
/// The official repositories that packages can move into.
const OFFICIAL_REPOS: [&str; 3] = ["core", "extra", "multilib"];

/// The name a relation is satisfied by: a package name, or a shared object name.
pub fn relation_name(relation: &RelationOrSoname) -> String {
    match relation {
        RelationOrSoname::Relation(relation) => relation.name.to_string(),
        RelationOrSoname::SonameV1(
            SonameV1::Basic(name)
            | SonameV1::Unversioned { name, .. }
            | SonameV1::Explicit { name, .. },
        ) => name.to_string(),
        RelationOrSoname::SonameV2(soname) => soname.to_string(),
    }
}

/// A package in a repository database; relations are reduced to the names that satisfy them.
#[derive(Debug, Clone)]
pub struct Package {
    pub name: String,
    pub base: String,
    pub version: FullVersion,
    pub filename: String,
    pub depends: Vec<String>,
    pub optdepends: Vec<String>,
    pub makedepends: Vec<String>,
    pub provides: Vec<String>,
}

impl From<RepoDescFile> for Package {
    fn from(desc: RepoDescFile) -> Self {
        let desc: RepoDescFileV2 = match desc {
            RepoDescFile::V1(desc) => desc.into(),
            RepoDescFile::V2(desc) => desc,
        };
        Self {
            name: desc.name.to_string(),
            base: desc.base.to_string(),
            version: desc.version,
            filename: desc.file_name.to_string(),
            depends: desc.dependencies.iter().map(relation_name).collect(),
            optdepends: desc
                .optional_dependencies
                .iter()
                .map(|dep| dep.name().to_string())
                .collect(),
            makedepends: desc
                .make_dependencies
                .iter()
                .map(|dep| dep.name.to_string())
                .collect(),
            provides: desc.provides.iter().map(relation_name).collect(),
        }
    }
}

impl Package {
    /// Run-time and optional dependencies.
    pub fn runtime_depends(&self) -> impl Iterator<Item = &str> {
        self.depends
            .iter()
            .chain(&self.optdepends)
            .map(String::as_str)
    }

    /// Run-time, optional and build dependencies.
    pub fn all_depends(&self) -> impl Iterator<Item = &str> {
        self.runtime_depends()
            .chain(self.makedepends.iter().map(String::as_str))
    }
}

/// The packages of one repository database.
pub struct Db {
    name: String,
    packages: BTreeMap<String, Package>,
    /// Every package name and everything the packages provide.
    provided: HashSet<String>,
    /// The entries that don't parse, by package name.
    unreadable: BTreeMap<String, EntryName>,
}

impl Db {
    /// Reads a database; entries that don't parse are reported and left out.
    pub fn read(name: &str, path: &Path) -> Result<Self> {
        let (packages, unreadable) =
            read_packages(path).with_context(|| format!("reading {}", path.display()))?;
        let provided = packages
            .values()
            .flat_map(|package| std::iter::once(&package.name).chain(&package.provides))
            .cloned()
            .collect();
        Ok(Self {
            name: name.to_owned(),
            packages,
            provided,
            unreadable,
        })
    }

    /// The entries that don't parse, by package name.
    pub const fn unreadable(&self) -> &BTreeMap<String, EntryName> {
        &self.unreadable
    }

    /// The official repositories pacman has synced.
    pub fn official() -> Result<Vec<Self>> {
        OFFICIAL_REPOS
            .into_iter()
            .map(|name| (name, PathBuf::from(SYNC_DIR).join(format!("{name}.db"))))
            .filter(|(_, path)| path.exists())
            .map(|(name, path)| Self::read(name, &path))
            .collect()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn get(&self, name: &str) -> Option<&Package> {
        self.packages.get(name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.packages.contains_key(name)
    }

    /// Packages in name order.
    pub fn packages(&self) -> impl Iterator<Item = &Package> {
        self.packages.values()
    }

    /// Whether a package is named `name` or provides it.
    pub fn satisfies(&self, name: &str) -> bool {
        self.provided.contains(name)
    }

    /// The version of a package built from `pkgbase`.
    pub fn base_version(&self, pkgbase: &str) -> Option<&FullVersion> {
        self.packages()
            .find(|package| package.base == pkgbase)
            .map(|package| &package.version)
    }

    pub fn has_base(&self, pkgbase: &str) -> bool {
        self.packages().any(|package| package.base == pkgbase)
    }
}

/// Parses the `desc` entry of every package directory in a database; also returns the names
/// of the packages whose entries don't parse.
fn read_packages(path: &Path) -> Result<(BTreeMap<String, Package>, BTreeMap<String, EntryName>)> {
    let mut archive = tar::Archive::new(decompressed(path)?);
    let mut packages = BTreeMap::new();
    let mut unreadable = BTreeMap::new();
    for entry in archive.entries()? {
        let mut entry = entry?;
        let entry_path = entry.path()?.into_owned();
        if entry_path.file_name().and_then(|file| file.to_str()) != Some("desc") {
            continue;
        }
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .with_context(|| format!("reading {}", entry_path.display()))?;
        match RepoDescFile::from_str(&text) {
            Ok(desc) => {
                let package = Package::from(desc);
                packages.insert(package.name.clone(), package);
            }
            Err(error) => {
                let dir = entry_path.parent().unwrap_or(&entry_path);
                warning!("Skipping {} in {}: {error}", dir.display(), path.display());
                // The directory is named after the package and its version.
                match dir.to_str().map(EntryName::from_str) {
                    Some(Ok(entry_name)) => {
                        unreadable.insert(entry_name.name.to_string(), entry_name);
                    }
                    _ => warning!("Cannot tell which package {} is", dir.display()),
                }
            }
        }
    }
    Ok((packages, unreadable))
}

/// The pkgbase of a package file, from its `.PKGINFO`.
pub fn package_file_base(path: &Path) -> Result<String> {
    let read = || -> Result<String> {
        let mut archive = tar::Archive::new(decompressed(path)?);
        for entry in archive.entries()? {
            let mut entry = entry?;
            if entry.path()?.as_os_str() != ".PKGINFO" {
                continue;
            }
            let mut text = String::new();
            entry.read_to_string(&mut text)?;
            return Ok(match PackageInfo::from_str(&text)? {
                PackageInfo::V1(info) => info.pkgbase.to_string(),
                PackageInfo::V2(info) => info.pkgbase.to_string(),
            });
        }
        Err(anyhow!("no .PKGINFO"))
    };
    read().with_context(|| format!("reading {}", path.display()))
}

/// A reader of a file's contents, decompressed by their magic number.
fn decompressed(path: &Path) -> Result<Box<dyn Read>> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut reader = BufReader::new(file);
    let magic = reader.fill_buf()?;
    Ok(if magic.starts_with(&[0x1f, 0x8b]) {
        Box::new(flate2::bufread::MultiGzDecoder::new(reader))
    } else if magic.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Box::new(
            ruzstd::decoding::StreamingDecoder::new(reader)
                .map_err(|error| anyhow!("reading zstd: {error}"))?,
        )
    } else if magic.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0]) {
        let mut data = Vec::new();
        lzma_rs::xz_decompress(&mut reader, &mut data)
            .map_err(|error| anyhow!("reading xz: {error}"))?;
        Box::new(Cursor::new(data))
    } else {
        Box::new(reader)
    })
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use alpm_repo_db::desc::RepoDescFile;

    use super::{Db, Package};

    const DESC: &str = "%FILENAME%
86box-6.0-1-x86_64.pkg.tar.zst

%NAME%
86box

%BASE%
86box

%VERSION%
6.0-1

%DESC%
An emulator

%CSIZE%
1

%ISIZE%
2

%SHA256SUM%
7f7a13e2ff751792bd187b7eec127ee1564f9eb1d9c8a443c092d89b25d0d9f6

%ARCH%
x86_64

%BUILDDATE%
1780216500

%PACKAGER%
Someone <someone@example.com>

%PROVIDES%
86box-bin=6.0
libfoo.so=1-64

%DEPENDS%
qt6-base
sdl2>=2
libbar.so=2-64

%OPTDEPENDS%
86box-roms: ROM files

%MAKEDEPENDS%
cmake>=3.21

";

    #[test]
    fn reduces_relations_to_names() {
        let package = Package::from(RepoDescFile::from_str(DESC).unwrap());
        assert_eq!(package.name, "86box");
        assert_eq!(package.base, "86box");
        assert_eq!(package.version.to_string(), "6.0-1");
        assert_eq!(package.filename, "86box-6.0-1-x86_64.pkg.tar.zst");
        assert_eq!(package.depends, ["qt6-base", "sdl2", "libbar.so"]);
        assert_eq!(package.optdepends, ["86box-roms"]);
        assert_eq!(package.makedepends, ["cmake"]);
        assert_eq!(package.provides, ["86box-bin", "libfoo.so"]);
    }

    #[test]
    fn reports_unreadable_entries_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db.tar");
        let mut builder = tar::Builder::new(std::fs::File::create(&path).unwrap());
        let unreadable = DESC.replace("Someone <someone@example.com>", "Unknown Packager");
        for (entry, text) in [
            ("86box-6.0-1/desc", DESC),
            ("munt-qt-2.8.2-1/desc", unreadable.as_str()),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, entry, text.as_bytes())
                .unwrap();
        }
        builder.finish().unwrap();
        drop(builder);

        let db = Db::read("test", &path).unwrap();
        assert!(db.contains("86box"));
        assert_eq!(db.unreadable().keys().collect::<Vec<_>>(), ["munt-qt"]);
    }

    #[test]
    fn rejects_an_unknown_packager() {
        let desc = DESC.replace("Someone <someone@example.com>", "Unknown Packager");
        assert!(RepoDescFile::from_str(&desc).is_err());
    }
}
