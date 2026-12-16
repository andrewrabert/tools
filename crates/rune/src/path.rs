//! Paths, which scripts hold as strings.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use etcetera::BaseStrategy;
use etcetera::base_strategy::Xdg;
use rune::{Any, ContextError, Module};

use crate::error::Error;

/// `path` as scripts hold it.
pub fn text(path: PathBuf) -> Result<String, Error> {
    path.into_os_string()
        .into_string()
        .map_err(|path| Error::PathEncoding(path.into()))
}

/// What is at a path.
#[derive(Any, Debug, Clone, Copy, PartialEq, Eq)]
#[rune(item = ::path)]
enum Kind {
    #[rune(constructor)]
    File,
    #[rune(constructor)]
    Directory,
    #[rune(constructor)]
    Symlink,
    /// A device, socket or pipe.
    #[rune(constructor)]
    Special,
}

#[rune::function]
fn kind(path: &str) -> Result<Option<Kind>, Error> {
    let file_type = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata.file_type(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::path("inspecting", path)(error)),
    };
    Ok(Some(if file_type.is_symlink() {
        Kind::Symlink
    } else if file_type.is_dir() {
        Kind::Directory
    } else if file_type.is_file() {
        Kind::File
    } else {
        Kind::Special
    }))
}

#[rune::function]
fn join(base: &str, rest: &str) -> Result<String, Error> {
    text(Path::new(base).join(rest))
}

#[rune::function]
fn parent(path: &str) -> Result<Option<String>, Error> {
    Path::new(path)
        .parent()
        .map(|parent| text(parent.to_owned()))
        .transpose()
}

#[rune::function]
fn name(path: &str) -> Result<Option<String>, Error> {
    Path::new(path)
        .file_name()
        .map(|name| text(name.into()))
        .transpose()
}

#[rune::function]
fn extension(path: &str) -> Result<Option<String>, Error> {
    Path::new(path)
        .extension()
        .map(|extension| text(extension.into()))
        .transpose()
}

#[rune::function]
fn home() -> Result<String, Error> {
    text(etcetera::home_dir().map_err(|error| Error::Home(io::Error::other(error)))?)
}

fn xdg() -> Result<Xdg, Error> {
    Xdg::new().map_err(|error| Error::Home(io::Error::other(error)))
}

#[rune::function]
fn cache() -> Result<String, Error> {
    text(xdg()?.cache_dir())
}

#[rune::function]
fn config() -> Result<String, Error> {
    text(xdg()?.config_dir())
}

#[rune::function]
fn data() -> Result<String, Error> {
    text(xdg()?.data_dir())
}

#[rune::function]
fn runtime() -> Result<String, Error> {
    text(xdg()?.runtime_dir().ok_or(Error::RuntimeDirectory)?)
}

/// Paths, and the user's base directories.
#[rune::module(::path)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.ty::<Kind>()?;
    module.function_meta(kind)?;
    module.function_meta(join)?;
    module.function_meta(parent)?;
    module.function_meta(name)?;
    module.function_meta(extension)?;
    module.function_meta(home)?;
    module.function_meta(cache)?;
    module.function_meta(config)?;
    module.function_meta(data)?;
    module.function_meta(runtime)?;
    Ok(module)
}
