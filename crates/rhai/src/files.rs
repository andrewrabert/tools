//! Files: their contents, mode and owner.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

const PERMISSION_BITS: u32 = 0o7777;
/// What the umask is taken from for a new file.
const NEW_FILE_MODE: u32 = 0o666;

/// Files, which a path names. CONTENTS is a string or a blob.
#[export_module]
pub mod functions {
    use rhai::INT;
    use std::fs::{self, File, Permissions};
    use std::io::{self, Write};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;
    use std::time::SystemTime;

    use nix::unistd::{Gid, Group, Uid, User};
    use rhai::Blob;

    use super::{NEW_FILE_MODE, PERMISSION_BITS};
    use crate::contents::Contents;
    use crate::error::Error;

    /// The file's text.
    #[rhai_fn(return_raw)]
    pub fn read(path: &str) -> Result<String, Box<EvalAltResult>> {
        Ok(fs::read_to_string(path).map_err(Error::path("reading", path))?)
    }

    /// The file's bytes.
    #[rhai_fn(return_raw)]
    pub fn read_bytes(path: &str) -> Result<Blob, Box<EvalAltResult>> {
        Ok(fs::read(path).map_err(Error::path("reading", path))?)
    }

    /// Writes CONTENTS to the file, in place of what it held.
    #[rhai_fn(return_raw)]
    pub fn write(path: &str, contents: Dynamic) -> Result<(), Box<EvalAltResult>> {
        let Contents(contents) = Contents::try_from(contents)?;
        Ok(fs::write(path, contents).map_err(Error::path("writing", path))?)
    }

    /// Replaces the file with CONTENTS in one step, keeping the mode of the one it replaces.
    #[rhai_fn(return_raw)]
    pub fn write_atomic(path: &str, contents: Dynamic) -> Result<(), Box<EvalAltResult>> {
        let Contents(contents) = Contents::try_from(contents)?;
        let directory = Path::new(path)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut replacement = tempfile::Builder::new()
            .permissions(Permissions::from_mode(NEW_FILE_MODE))
            .tempfile_in(directory)
            .map_err(Error::path("writing", path))?;
        match fs::metadata(path) {
            Ok(existing) => replacement
                .as_file()
                .set_permissions(existing.permissions()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
        .and_then(|()| replacement.write_all(&contents))
        .and_then(|()| replacement.as_file().sync_all())
        .and_then(|()| {
            replacement
                .persist(path)
                .map(drop)
                .map_err(|error| error.error)
        })
        .map_err(Error::path("writing", path))?;
        Ok(())
    }

    #[rhai_fn(return_raw)]
    pub fn copy(from: &str, to: &str) -> Result<(), Box<EvalAltResult>> {
        fs::copy(from, to).map_err(|source| Error::Copy {
            from: from.into(),
            to: to.into(),
            source,
        })?;
        Ok(())
    }

    /// Creates the file, or updates its modification time.
    #[rhai_fn(return_raw)]
    pub fn touch(path: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(File::options()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|file| file.set_modified(SystemTime::now()))
            .map_err(Error::path("touching", path))?)
    }

    /// Deletes a file or symlink; nothing there is already deleted.
    #[rhai_fn(return_raw)]
    pub fn delete(path: &str) -> Result<(), Box<EvalAltResult>> {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(Error::path("deleting", path)(error).into())
            }
            _ => Ok(()),
        }
    }

    /// The permission bits, such as 0o644.
    #[rhai_fn(return_raw)]
    pub fn mode(path: &str) -> Result<INT, Box<EvalAltResult>> {
        let metadata = fs::metadata(path).map_err(Error::path("inspecting", path))?;
        Ok(INT::from(metadata.mode() & PERMISSION_BITS))
    }

    #[rhai_fn(return_raw)]
    pub fn set_mode(path: &str, mode: INT) -> Result<(), Box<EvalAltResult>> {
        let bits = u32::try_from(mode)
            .ok()
            .filter(|bits| bits & !PERMISSION_BITS == 0)
            .ok_or(Error::Mode(mode))?;
        Ok(fs::set_permissions(path, Permissions::from_mode(bits))
            .map_err(Error::path("setting the mode of", path))?)
    }

    /// The owner's name, or their number when no user has it.
    #[rhai_fn(return_raw)]
    pub fn owner(path: &str) -> Result<String, Box<EvalAltResult>> {
        let uid = fs::metadata(path)
            .map_err(Error::path("inspecting", path))?
            .uid();
        let user = User::from_uid(Uid::from_raw(uid)).map_err(|source| Error::Lookup {
            what: format!("user {uid}"),
            source: source.into(),
        })?;
        Ok(user.map_or_else(|| uid.to_string(), |user| user.name))
    }

    /// The group's name, or its number when no group has it.
    #[rhai_fn(return_raw)]
    pub fn group(path: &str) -> Result<String, Box<EvalAltResult>> {
        let gid = fs::metadata(path)
            .map_err(Error::path("inspecting", path))?
            .gid();
        let group = Group::from_gid(Gid::from_raw(gid)).map_err(|source| Error::Lookup {
            what: format!("group {gid}"),
            source: source.into(),
        })?;
        Ok(group.map_or_else(|| gid.to_string(), |group| group.name))
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
