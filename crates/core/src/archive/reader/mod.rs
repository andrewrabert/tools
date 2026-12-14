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

use crate::archive::listing::Contents;
use crate::archive::password::Password;
use crate::archive::{Error, Overwrite, Result};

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
    /// # Errors
    /// Returns an error if the destination is a stream.
    pub const fn directory(&self) -> Result<&Path> {
        match self.destination {
            Destination::Directory(directory) => Ok(directory),
            Destination::Stream(_) => Err(Error::StdoutUnsupported),
        }
    }

    /// # Errors
    /// Returns an error if single members are requested.
    pub const fn every_member(&self) -> Result<()> {
        if !self.members.is_empty() {
            return Err(Error::MembersUnsupported);
        }
        Ok(())
    }

    /// # Errors
    /// Returns an error if existing files are to be replaced.
    pub const fn keeping_existing(&self) -> Result<()> {
        if matches!(self.overwrite, Overwrite::Replace) {
            return Err(Error::OverwriteUnsupported);
        }
        Ok(())
    }

    /// # Errors
    /// Returns an error if a password is given.
    pub const fn without_password(&self) -> Result<()> {
        if self.password.is_some() {
            return Err(Error::PasswordUnsupported);
        }
        Ok(())
    }
}

/// # Errors
/// Returns an error if `archive` has no file name.
pub fn file_name(archive: &Path) -> Result<&OsStr> {
    archive.file_name().ok_or_else(|| Error::NoFileName {
        path: archive.to_owned(),
    })
}

/// # Errors
/// Returns an error if `archive` has no file name.
pub fn file_stem(archive: &Path) -> Result<&OsStr> {
    archive.file_stem().ok_or_else(|| Error::NoFileName {
        path: archive.to_owned(),
    })
}

pub trait Reader: std::fmt::Debug + Sync {
    /// # Errors
    /// Returns an error if a program the reader runs is not installed.
    fn check(&self) -> Result<()>;

    /// # Errors
    /// Returns an error if `archive` cannot be listed.
    fn contents(&self, archive: &Path) -> Result<Contents>;

    /// # Errors
    /// Returns an error if the volumes of `archive` cannot be told.
    fn volumes(&self, archive: &Path, password: Option<&Password>) -> Result<Vec<PathBuf>> {
        if password.is_some() {
            return Err(Error::PasswordUnsupported);
        }
        Ok(vec![archive.to_owned()])
    }

    /// # Errors
    /// Returns an error if the archive of `request` cannot be extracted as asked.
    fn extract(&self, request: &Request) -> Result<()>;
}

pub use self::cabextract::Cabextract;
pub use self::cpio::Cpio;
pub use self::cue_sheet::CueSheet;
pub use self::dolphin::{DolphinGcm, DolphinRvz};
pub use self::gnu_tar::GnuTar;
pub use self::gog_linux::GogLinux;
pub use self::innoextract::Innoextract;
pub use self::nsz::Nsz;
pub use self::seven_zip::SevenZip;
pub use self::stream::{Brotli, Bzip2, Gzip, Lz4, Pbzip2, Pigz, Pixz, Xz, Zstd};
pub use self::udisksctl::Udisksctl;
pub use self::unace::Unace;
pub use self::unarchiver::Unarchiver;
pub use self::unrar::Unrar;
pub use self::unshield::Unshield;
pub use self::unsquashfs::Unsquashfs;
pub use self::unzip::Unzip;
pub use self::xorriso::Xorriso;
