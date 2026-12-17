//! Paths, which scripts hold as strings.

use std::io;
use std::path::PathBuf;

use etcetera::base_strategy::Xdg;
// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

use crate::error::Error;

/// `path` as scripts hold it.
pub fn text(path: PathBuf) -> Result<String, Error> {
    path.into_os_string()
        .into_string()
        .map_err(|path| Error::PathEncoding(path.into()))
}

fn xdg() -> Result<Xdg, Error> {
    Xdg::new().map_err(|error| Error::Home(io::Error::other(error)))
}

/// Paths, and the user's base directories.
#[export_module]
pub mod functions {
    use std::fs;
    use std::io;
    use std::path::Path;

    use etcetera::BaseStrategy;

    use crate::error::Error;
    use crate::path::{text, xdg};

    /// What is at the path, without following a symlink there: "file", "directory", "symlink",
    /// or "special" for a device, socket or pipe; () for nothing.
    #[rhai_fn(return_raw)]
    pub fn kind(path: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let file_type = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata.file_type(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Dynamic::UNIT),
            Err(error) => return Err(Error::path("inspecting", path)(error).into()),
        };
        Ok(if file_type.is_symlink() {
            "symlink"
        } else if file_type.is_dir() {
            "directory"
        } else if file_type.is_file() {
            "file"
        } else {
            "special"
        }
        .into())
    }

    /// The base with the rest after it, or the rest itself when it is absolute.
    #[rhai_fn(return_raw)]
    pub fn join(base: &str, rest: &str) -> Result<String, Box<EvalAltResult>> {
        Ok(text(Path::new(base).join(rest))?)
    }

    /// The path without its last part, or ().
    #[rhai_fn(return_raw)]
    pub fn parent(path: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        Ok(match Path::new(path).parent() {
            Some(parent) => text(parent.to_owned())?.into(),
            None => Dynamic::UNIT,
        })
    }

    /// The last part of the path, or ().
    #[rhai_fn(return_raw)]
    pub fn name(path: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        Ok(match Path::new(path).file_name() {
            Some(name) => text(name.into())?.into(),
            None => Dynamic::UNIT,
        })
    }

    /// What follows the last dot of the last part, or ().
    #[rhai_fn(return_raw)]
    pub fn extension(path: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        Ok(match Path::new(path).extension() {
            Some(extension) => text(extension.into())?.into(),
            None => Dynamic::UNIT,
        })
    }

    /// The user's home directory.
    #[rhai_fn(return_raw)]
    pub fn home() -> Result<String, Box<EvalAltResult>> {
        Ok(text(
            etcetera::home_dir().map_err(|error| Error::Home(io::Error::other(error)))?,
        )?)
    }

    /// The XDG cache directory, such as ~/.cache.
    #[rhai_fn(return_raw)]
    pub fn cache() -> Result<String, Box<EvalAltResult>> {
        Ok(text(xdg()?.cache_dir())?)
    }

    /// The XDG config directory, such as ~/.config.
    #[rhai_fn(return_raw)]
    pub fn config() -> Result<String, Box<EvalAltResult>> {
        Ok(text(xdg()?.config_dir())?)
    }

    /// The XDG data directory, such as ~/.local/share.
    #[rhai_fn(return_raw)]
    pub fn data() -> Result<String, Box<EvalAltResult>> {
        Ok(text(xdg()?.data_dir())?)
    }

    /// `XDG_RUNTIME_DIR`; throws if it is not set.
    #[rhai_fn(return_raw)]
    pub fn runtime() -> Result<String, Box<EvalAltResult>> {
        Ok(text(xdg()?.runtime_dir().ok_or(Error::RuntimeDirectory)?)?)
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
