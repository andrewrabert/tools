use std::path::Path;

use crate::tools::preview::mime::MimeType;

pub enum Previewer {
    Archive,
    CueSheet,
    JavaArchive,
    Text,
    Matroska,
    Media,
    Epub,
    Executable,
    Exif,
    IccProfile,
    Jxl,
    Tiff,
    BareImage,
    Image,
    Binary,
}

impl Previewer {
    pub fn for_file(mime: &MimeType, file: &Path) -> Self {
        match mime.as_str() {
            "application/gzip"
            | "application/x-rpm"
            | "application/x-stuffit"
            | "application/vnd.comicbook+zip"
            | "application/vnd.comicbook-rar"
            | "application/vnd.efi.img"
            | "application/vnd.efi.iso"
            | "application/vnd.google-earth.kmz"
            | "application/vnd.ms-cab-compressed"
            | "application/vnd.rar"
            | "application/x-7z-compressed"
            | "application/x-ace"
            | "application/x-bzip-compressed-tar"
            | "application/x-bzip2-compressed-tar"
            | "application/x-cd-image"
            | "application/x-compressed-tar"
            | "application/x-iso9660-image"
            | "application/x-pak"
            | "application/x-rar"
            | "application/x-raw-disk-image"
            | "application/x-tar"
            | "application/x-xz-compressed-tar"
            | "application/x-zstd-compressed-tar"
            | "application/zip"
            | "application/zlib"
            | "application/zstd" => Self::Archive,
            "application/x-cue" => Self::CueSheet,
            "application/java-archive" => Self::JavaArchive,
            // xdg-mime reports go.mod files as audio/x-mod
            "audio/x-mod" | "audio/x-mpegurl" => Self::Text,
            "video/matroska" | "video/x-matroska" => Self::Matroska,
            "application/epub+zip" => Self::Epub,
            "application/vnd.microsoft.portable-executable"
            | "application/x-dosexec"
            | "application/x-ms-dos-executable"
            | "application/x-msdownload" => Self::Executable,
            "application/pdf" | "image/gif" | "image/x-canon-cr2" | "image/x-canon-cr3" => {
                Self::Exif
            }
            "application/vnd.iccprofile" => Self::IccProfile,
            "image/jxl" => Self::Jxl,
            "image/tiff" => Self::Tiff,
            "image/x-portable-pixmap" | "image/vnd.microsoft.icon" => Self::BareImage,
            "application/octet-stream" | "" => Self::for_unrecognized(file),
            other if other.starts_with("audio/") || other.starts_with("video/") => Self::Media,
            other if other.starts_with("image/") => Self::Image,
            _ => Self::Text,
        }
    }

    fn for_unrecognized(file: &Path) -> Self {
        let extension = file
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase());
        match extension.as_deref() {
            Some("rvz") => Self::Archive,
            Some("umx") => Self::Media,
            _ => Self::Binary,
        }
    }
}
