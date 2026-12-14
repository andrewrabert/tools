use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::archive::process;
use crate::archive::reader::{
    Brotli, Bzip2, Cabextract, Cpio, CueSheet, DolphinGcm, DolphinRvz, GnuTar, GogLinux, Gzip,
    Innoextract, Lz4, Nsz, Pbzip2, Pigz, Pixz, Reader, SevenZip, Udisksctl, Unace, Unarchiver,
    Unrar, Unshield, Unsquashfs, Unzip, Xorriso, Xz, Zstd,
};
use crate::archive::{Error, Result};
use crate::cue;

const SIGNATURE_LENGTH: u64 = 16;
const ACE_SIGNATURE_OFFSET: usize = 7;
const GOG_MARKER_OFFSET: u64 = 271;
const GOG_MARKER: &[u8] = b"# with modifications for mojosetup and GOG.com installer.\n";
const VOLUME_DESCRIPTOR_OFFSET: u64 = 32769;
const VOLUME_DESCRIPTORS: [&[u8]; 6] = [b"CD001", b"BEA01", b"NSR02", b"NSR03", b"BOOT2", b"TEA01"];

fn read_at(file: &mut File, offset: u64, length: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    file.seek(SeekFrom::Start(offset))?;
    file.by_ref().take(length).read_to_end(&mut data)?;
    Ok(data)
}

#[must_use]
pub fn is_seven_zip(start: &[u8]) -> bool {
    start.starts_with(b"7z\xbc\xaf'\x1c")
}

fn suffixes(archive: &Path) -> Vec<String> {
    let Some(name) = archive.file_name() else {
        return Vec::new();
    };
    let name = name.to_string_lossy().to_ascii_lowercase();
    if name.ends_with('.') {
        return Vec::new();
    }
    name.trim_start_matches('.')
        .split('.')
        .skip(1)
        .map(str::to_owned)
        .collect()
}

fn preferring(
    preferred: &'static dyn Reader,
    program: &str,
    fallback: &'static dyn Reader,
) -> &'static dyn Reader {
    if process::installed(program) {
        preferred
    } else {
        fallback
    }
}

/// # Errors
/// Returns an error if `archive` cannot be read or no reader supports it.
pub fn reader(archive: &Path) -> Result<&'static dyn Reader> {
    let suffixes = suffixes(archive);
    let last = suffixes.last().map(String::as_str);
    let is_tarball = suffixes
        .iter()
        .rev()
        .nth(1)
        .is_some_and(|inner| inner == "tar");

    let mut file = File::open(archive).map_err(|source| Error::Open {
        path: archive.to_owned(),
        source,
    })?;
    let start = read_at(&mut file, 0, SIGNATURE_LENGTH).map_err(|source| Error::Read {
        path: archive.to_owned(),
        source,
    })?;
    let starts_with = |signature: &[u8]| start.starts_with(signature);

    if let Some(reader) = signature(&start, last, is_tarball) {
        return Ok(reader);
    }
    if starts_with(b"MZ") {
        let installers: [&'static dyn Reader; 2] = [&Innoextract, &Unzip];
        for installer in installers {
            installer.check()?;
            if installer.contents(archive).is_ok() {
                return Ok(installer);
            }
        }
    }
    if starts_with(b"hsqs") {
        return Ok(&Unsquashfs);
    }
    if starts_with(b"!<arch>\n") {
        return Ok(&SevenZip);
    }
    if starts_with(b"StuffIt (c)1997-") {
        return Ok(&Unarchiver);
    }
    if starts_with(b"#!/bin/sh\n")
        && read_at(&mut file, GOG_MARKER_OFFSET, GOG_MARKER.len() as u64).map_err(Error::Io)?
            == GOG_MARKER
    {
        return Ok(&GogLinux);
    }
    if start
        .get(ACE_SIGNATURE_OFFSET..)
        .is_some_and(|rest| rest.starts_with(b"**ACE**"))
    {
        return Ok(&Unace);
    }

    let descriptor = read_at(&mut file, VOLUME_DESCRIPTOR_OFFSET, 5).map_err(Error::Io)?;
    if VOLUME_DESCRIPTORS.contains(&descriptor.as_slice()) && Xorriso.contents(archive).is_ok() {
        return Ok(&Xorriso);
    }

    match last {
        Some(cue::EXTENSION) if CueSheet.contents(archive).is_ok() => {
            return Ok(&CueSheet);
        }
        Some("rvz") => return Ok(&DolphinRvz),
        Some("gcm") => return Ok(&DolphinGcm),
        Some("nsz") => return Ok(&Nsz),
        // brotli has no file signature
        Some("br") => return Ok(&Brotli),
        Some("img") => return Ok(&SevenZip),
        // images that are not ISO 9660, such as Blu-rays
        Some("iso") => return Ok(&Udisksctl),
        // some tars lack the signature
        Some("tar") => return Ok(&GnuTar),
        _ => {}
    }

    let listed_by_seven_zip = SevenZip
        .contents(archive)
        .is_ok_and(|contents| !contents.is_empty());
    if listed_by_seven_zip {
        return Ok(&SevenZip);
    }
    Err(Error::Unsupported {
        path: archive.to_owned(),
    })
}

fn signature(start: &[u8], last: Option<&str>, is_tarball: bool) -> Option<&'static dyn Reader> {
    let starts_with = |signature: &[u8]| start.starts_with(signature);
    if starts_with(b"ustar\x0000") || starts_with(b"ustar  \x00") {
        return Some(&GnuTar);
    }
    if starts_with(b"Rar!\x1a\x07\x00") || starts_with(b"Rar!\x1a\x07\x01\x00") {
        return Some(&Unrar);
    }
    if is_seven_zip(start) {
        return Some(&SevenZip);
    }
    if starts_with(b"PK\x03\x04") || starts_with(b"PK\x05\x06") || starts_with(b"PK\x07\x08") {
        // 7z copes with multipart zips; unzip does not.
        return Some(match SevenZip.check() {
            Ok(()) => &SevenZip,
            Err(_) => &Unzip,
        });
    }
    if starts_with(b"MSCF") {
        return Some(&Cabextract);
    }
    if starts_with(b"ISc(") {
        return Some(&Unshield);
    }
    if starts_with(b"\x04\"M\x18") {
        return Some(&Lz4);
    }
    if starts_with(b"\x1f\x8b") {
        return Some(if last == Some("tgz") || is_tarball {
            &GnuTar
        } else {
            preferring(&Pigz, "pigz", &Gzip)
        });
    }
    if starts_with(b"BZh") {
        return Some(if is_tarball {
            &GnuTar
        } else {
            preferring(&Pbzip2, "pbzip2", &Bzip2)
        });
    }
    if starts_with(b"\xfd7zXZ\x00") {
        return Some(if last == Some("txz") || is_tarball {
            &GnuTar
        } else {
            preferring(&Pixz, "pixz", &Xz)
        });
    }
    if starts_with(b"(\xb5/\xfd") {
        return Some(if is_tarball { &GnuTar } else { &Zstd });
    }
    if starts_with(b"070701") || starts_with(b"070702") || starts_with(b"070707") {
        return Some(&Cpio);
    }
    None
}
