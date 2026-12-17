//! Symbolic links.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

/// Symbolic links.
#[export_module]
pub mod functions {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    use crate::error::Error;
    use crate::path::text;

    /// Creates a symlink at the path that points at the target.
    #[rhai_fn(return_raw)]
    pub fn create(path: &str, target: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(symlink(target, path).map_err(|source| Error::Symlink {
            path: path.into(),
            source,
        })?)
    }

    /// Puts the symlink in place of the file or symlink at the path in one step.
    #[rhai_fn(return_raw)]
    pub fn replace(path: &str, target: &str) -> Result<(), Box<EvalAltResult>> {
        let directory = Path::new(path)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        Ok(tempfile::Builder::new()
            .make_in(directory, |temporary| symlink(target, temporary))
            .and_then(|link| link.persist(path).map(drop).map_err(|error| error.error))
            .map_err(|source| Error::Symlink {
                path: path.into(),
                source,
            })?)
    }

    /// What the symlink points at, as written.
    #[rhai_fn(return_raw)]
    pub fn target(path: &str) -> Result<String, Box<EvalAltResult>> {
        Ok(text(
            fs::read_link(path).map_err(Error::path("reading the symlink", path))?,
        )?)
    }

    /// The absolute path with every symlink followed; throws if nothing is at the end.
    #[rhai_fn(return_raw)]
    pub fn resolve(path: &str) -> Result<String, Box<EvalAltResult>> {
        Ok(text(
            fs::canonicalize(path).map_err(Error::path("resolving", path))?,
        )?)
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
