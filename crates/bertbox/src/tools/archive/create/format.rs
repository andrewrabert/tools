use std::ffi::OsString;
use std::path::Path;

use clap::ValueEnum;

#[derive(Clone, Copy, ValueEnum)]
pub enum Format {
    #[value(name = "7z")]
    SevenZip,
    Cbz,
    Epub,
    Iso,
    Gz,
    Nsz,
    Rvz,
    Tar,
    #[value(name = "tar.gz")]
    TarGz,
    #[value(name = "tar.xz")]
    TarXz,
    #[value(name = "tar.zst")]
    TarZst,
    Xz,
    Zip,
    Zst,
    #[value(name = "sparse:tar.zst")]
    SparseTarZst,
}

impl Format {
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::SevenZip => ".7z",
            Self::Cbz => ".cbz",
            Self::Epub => ".epub",
            Self::Iso => ".iso",
            Self::Gz => ".gz",
            Self::Nsz => ".nsz",
            Self::Rvz => ".rvz",
            Self::Tar => ".tar",
            Self::TarGz => ".tar.gz",
            Self::TarXz => ".tar.xz",
            Self::TarZst | Self::SparseTarZst => ".tar.zst",
            Self::Xz => ".xz",
            Self::Zip => ".zip",
            Self::Zst => ".zst",
        }
    }

    pub fn base_name(self, source: &Path) -> OsString {
        let name = source.file_name().unwrap_or(source.as_os_str());
        match self {
            Self::Nsz => {
                let is_nsp = source
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("nsp"));
                match (is_nsp, source.file_stem()) {
                    (true, Some(stem)) => stem.to_owned(),
                    _ => name.to_owned(),
                }
            }
            _ => name.to_owned(),
        }
    }

    pub const fn protects_with_password(self) -> bool {
        matches!(self, Self::SevenZip)
    }
}
