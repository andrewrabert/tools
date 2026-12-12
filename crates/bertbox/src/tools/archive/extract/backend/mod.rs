pub mod cabextract;
pub mod cpio;
pub mod cue_sheet;
pub mod dolphin;
pub mod gnu_tar;
pub mod gog_linux;
pub mod innoextract;
pub mod nsz;
pub mod seven_zip;
pub mod stream;
pub mod udisksctl;
pub mod unace;
pub mod unarchiver;
pub mod unrar;
pub mod unshield;
pub mod unsquashfs;
pub mod unzip;
pub mod xorriso;

use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::tools::archive::extract::config::Overwrite;
use crate::tools::archive::extract::listing::Contents;
use crate::tools::archive::password::Password;
use crate::tools::archive::process;

pub const TEMP_PREFIX: &str = ".extract_";

pub enum Destination<'a> {
    Directory(&'a Path),
    Stream(&'a OwnedFd),
}

pub struct Request<'a> {
    pub archive: &'a Path,
    pub destination: Destination<'a>,
    pub members: &'a [String],
    pub password: Option<&'a Password>,
    pub overwrite: Overwrite,
}

impl Request<'_> {
    pub fn directory(&self) -> Result<&Path> {
        match self.destination {
            Destination::Directory(directory) => Ok(directory),
            Destination::Stream(_) => bail!("this archive type cannot be extracted to stdout"),
        }
    }

    pub fn every_member(&self) -> Result<()> {
        if !self.members.is_empty() {
            bail!("this archive type cannot extract single members");
        }
        Ok(())
    }

    pub fn keeping_existing(&self) -> Result<()> {
        if matches!(self.overwrite, Overwrite::Replace) {
            bail!("this archive type cannot overwrite existing files");
        }
        Ok(())
    }

    pub fn without_password(&self) -> Result<()> {
        if self.password.is_some() {
            bail!("this archive type cannot take a password");
        }
        Ok(())
    }
}

pub fn file_name(archive: &Path) -> Result<&OsStr> {
    archive
        .file_name()
        .with_context(|| format!("{} has no file name", archive.display()))
}

pub fn file_stem(archive: &Path) -> Result<&OsStr> {
    archive
        .file_stem()
        .with_context(|| format!("{} has no file name", archive.display()))
}

#[derive(Clone, Copy, Debug)]
pub enum Backend {
    Brotli,
    Bzip2,
    Cabextract,
    Cpio,
    CueSheet,
    DolphinGcm,
    DolphinRvz,
    GnuTar,
    GogLinux,
    Gzip,
    Innoextract,
    Lz4,
    Nsz,
    Pbzip2,
    Pigz,
    Pixz,
    SevenZip,
    Udisksctl,
    Unace,
    Unarchiver,
    Unrar,
    Unshield,
    Unsquashfs,
    Unzip,
    Xorriso,
    Xz,
    Zstd,
}

impl Backend {
    pub fn check(self) -> Result<()> {
        let programs: &[&str] = match self {
            Self::SevenZip => return seven_zip::program().map(drop),
            Self::GnuTar => return gnu_tar::check(),
            Self::CueSheet | Self::GogLinux => &[],
            Self::Brotli => &["brotli"],
            Self::Bzip2 => &["bzip2"],
            Self::Cabextract => &["cabextract"],
            Self::Cpio => &["cpio"],
            Self::DolphinGcm | Self::DolphinRvz => &["dolphin-tool"],
            Self::Gzip => &["gzip"],
            // unrar unpacks the .bin volumes of GOG installers
            Self::Innoextract => &["innoextract", "unrar"],
            Self::Lz4 => &["lz4"],
            Self::Nsz => &["nsz"],
            Self::Pbzip2 => &["pbzip2"],
            Self::Pigz => &["pigz"],
            Self::Pixz => &["pixz"],
            Self::Udisksctl => &["udisksctl"],
            Self::Unace => &["unace"],
            Self::Unarchiver => &["lsar", "unar"],
            Self::Unrar => &["unrar"],
            Self::Unshield => &["unshield"],
            Self::Unsquashfs => &["unsquashfs"],
            Self::Unzip => &["unzip"],
            Self::Xorriso => &["xorriso"],
            Self::Xz => &["xz"],
            Self::Zstd => &["zstd"],
        };
        programs
            .iter()
            .try_for_each(|program| process::require(program))
    }

    pub fn contents(self, archive: &Path) -> Result<Contents> {
        match self {
            Self::Brotli
            | Self::Bzip2
            | Self::Gzip
            | Self::Lz4
            | Self::Pbzip2
            | Self::Pigz
            | Self::Pixz
            | Self::Xz
            | Self::Zstd => stream::contents(archive),
            Self::Cabextract => cabextract::contents(archive),
            Self::Cpio => cpio::contents(archive),
            Self::CueSheet => cue_sheet::contents(archive),
            Self::DolphinGcm => dolphin::gcm_contents(archive),
            Self::DolphinRvz => dolphin::rvz_contents(archive),
            Self::GnuTar => gnu_tar::contents(archive),
            Self::GogLinux => gog_linux::contents(archive),
            Self::Innoextract => innoextract::contents(archive),
            Self::Nsz => nsz::contents(archive),
            Self::SevenZip => seven_zip::contents(archive),
            Self::Udisksctl => udisksctl::contents(archive),
            Self::Unace => unace::contents(archive),
            Self::Unarchiver => unarchiver::contents(archive),
            Self::Unrar => unrar::contents(archive),
            Self::Unshield => unshield::contents(archive),
            Self::Unsquashfs => unsquashfs::contents(archive),
            Self::Unzip => unzip::contents(archive),
            Self::Xorriso => xorriso::contents(archive),
        }
    }

    pub fn volumes(self, archive: &Path, password: Option<&Password>) -> Result<Vec<PathBuf>> {
        match self {
            Self::CueSheet => {
                if password.is_some() {
                    bail!("cue sheets cannot take a password");
                }
                cue_sheet::volumes(archive)
            }
            Self::Innoextract => Ok(innoextract::volumes(archive)),
            Self::SevenZip => seven_zip::volumes(archive, password),
            Self::Unarchiver => unarchiver::volumes(archive),
            Self::Unrar => unrar::volumes(archive),
            _ => Ok(vec![archive.to_owned()]),
        }
    }

    pub fn extract(self, request: &Request) -> Result<()> {
        match self {
            Self::Brotli => stream::brotli(request),
            Self::Bzip2 => stream::bzip2(request),
            Self::Cabextract => cabextract::extract(request),
            Self::Cpio => cpio::extract(request),
            Self::CueSheet => cue_sheet::extract(request),
            Self::DolphinGcm => dolphin::gcm_extract(request),
            Self::DolphinRvz => dolphin::rvz_extract(request),
            Self::GnuTar => gnu_tar::extract(request),
            Self::GogLinux => gog_linux::extract(request),
            Self::Gzip => stream::gzip(request),
            Self::Innoextract => innoextract::extract(request),
            Self::Lz4 => stream::lz4(request),
            Self::Nsz => nsz::extract(request),
            Self::Pbzip2 => stream::pbzip2(request),
            Self::Pigz => stream::pigz(request),
            Self::Pixz => stream::pixz(request),
            Self::SevenZip => seven_zip::extract(request),
            Self::Udisksctl => udisksctl::extract(request),
            Self::Unace => unace::extract(request),
            Self::Unarchiver => unarchiver::extract(request),
            Self::Unrar => unrar::extract(request),
            Self::Unshield => unshield::extract(request),
            Self::Unsquashfs => unsquashfs::extract(request),
            Self::Unzip => unzip::extract(request),
            Self::Xorriso => xorriso::extract(request),
            Self::Xz => stream::xz(request),
            Self::Zstd => stream::zstd(request),
        }
    }
}
