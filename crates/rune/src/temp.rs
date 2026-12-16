//! Files and directories deleted once the script no longer holds them.

use rune::{Any, ContextError, Module};
use tempfile::{NamedTempFile, TempDir, TempPath};

use crate::error::Error;
use crate::path::text;

#[derive(Any)]
#[rune(item = ::temp)]
struct File {
    #[rune(get)]
    path: String,
    _deleted_on_drop: TempPath,
}

impl File {
    #[rune::function(keep, path = Self::new)]
    fn new() -> Result<Self, Error> {
        let file = NamedTempFile::new()
            .map_err(Error::Temporary)?
            .into_temp_path();
        Ok(Self {
            path: text(file.to_path_buf())?,
            _deleted_on_drop: file,
        })
    }
}

#[derive(Any)]
#[rune(item = ::temp)]
struct Directory {
    #[rune(get)]
    path: String,
    _deleted_on_drop: TempDir,
}

impl Directory {
    #[rune::function(keep, path = Self::new)]
    fn new() -> Result<Self, Error> {
        let directory = TempDir::new().map_err(Error::Temporary)?;
        Ok(Self {
            path: text(directory.path().to_owned())?,
            _deleted_on_drop: directory,
        })
    }
}

/// Temporary files and directories.
#[rune::module(::temp)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.ty::<File>()?;
    module.function_meta(File::new__meta)?;
    module.ty::<Directory>()?;
    module.function_meta(Directory::new__meta)?;
    Ok(module)
}
