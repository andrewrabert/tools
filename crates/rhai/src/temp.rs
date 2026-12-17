//! Files and directories deleted once the script no longer holds them.

use std::rc::Rc;

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;
use tempfile::{TempDir, TempPath};

#[derive(Clone)]
pub struct File {
    path: String,
    _deleted_on_drop: Rc<TempPath>,
}

#[derive(Clone)]
pub struct Directory {
    path: String,
    _deleted_on_drop: Rc<TempDir>,
}

/// Temporary files and directories, deleted with all in them once the script no longer holds them.
#[export_module]
pub mod functions {
    use std::rc::Rc;

    use tempfile::{NamedTempFile, TempDir};

    use crate::error::Error;
    use crate::path::text;

    /// An empty file.
    pub type TempFile = super::File;
    /// An empty directory.
    pub type TempDirectory = super::Directory;

    #[rhai_fn(return_raw)]
    pub fn file() -> Result<TempFile, Box<EvalAltResult>> {
        let file = NamedTempFile::new()
            .map_err(Error::Temporary)?
            .into_temp_path();
        Ok(TempFile {
            path: text(file.to_path_buf())?,
            _deleted_on_drop: Rc::new(file),
        })
    }

    #[rhai_fn(return_raw)]
    pub fn directory() -> Result<TempDirectory, Box<EvalAltResult>> {
        let directory = TempDir::new().map_err(Error::Temporary)?;
        Ok(TempDirectory {
            path: text(directory.path().to_owned())?,
            _deleted_on_drop: Rc::new(directory),
        })
    }

    #[rhai_fn(get = "path", pure)]
    pub fn file_path(file: &mut TempFile) -> String {
        file.path.clone()
    }

    #[rhai_fn(get = "path", pure)]
    pub fn directory_path(directory: &mut TempDirectory) -> String {
        directory.path.clone()
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
