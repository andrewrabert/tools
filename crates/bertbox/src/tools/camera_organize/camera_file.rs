use std::path::Path;

/// What a photo or video is, which decides its part of the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Photo,
    Video,
}

/// What a file on a camera's storage is, told by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraFile {
    Medium(Medium),
    /// An index the camera keeps of its own files, of no use elsewhere.
    Catalog,
    Script,
    Unknown,
}

impl CameraFile {
    pub fn of(path: &Path) -> Self {
        let extension = path
            .extension()
            .map_or_default(|extension| extension.to_string_lossy().to_lowercase());
        match extension.as_str() {
            "cr3" | "jpg" | "jpeg" | "jxl" | "png" => Self::Medium(Medium::Photo),
            "mkv" | "mp4" | "mov" => Self::Medium(Medium::Video),
            "ctg" => Self::Catalog,
            "sh" => Self::Script,
            _ => Self::Unknown,
        }
    }
}
