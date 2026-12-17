//! What `tempfile.py` makes files and directories with.

use std::fs::Permissions;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf, absolute};

use monty_types::{CallArgs, MontyObject};
use serde::Deserialize;
use tempfile::Builder;

use crate::arguments;
use crate::error::Error;
use crate::machine::{Environment, Machine};

/// The variables that name the directory for temporary files, the first usable one taking
/// precedence.
const DIRECTORY_VARIABLES: [&str; 3] = ["TMPDIR", "TEMP", "TMP"];
const DEFAULT_DIRECTORY: &str = "/tmp";
const RANDOM_CHARACTERS: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Temporary {
    suffix: Option<String>,
    prefix: Option<String>,
    dir: Option<PathBuf>,
}

impl Temporary {
    fn parent(&self, environment: &Environment) -> Result<PathBuf, Error> {
        let parent = self.dir.clone().unwrap_or_else(|| {
            DIRECTORY_VARIABLES
                .iter()
                .filter_map(|variable| environment.get(variable))
                .map(Path::new)
                .find(|directory| directory.is_dir())
                .unwrap_or_else(|| DEFAULT_DIRECTORY.as_ref())
                .to_owned()
        });
        absolute(&parent).map_err(Error::path(parent))
    }

    fn builder(&self) -> Builder<'_, '_> {
        let mut builder = Builder::new();
        builder
            .prefix(self.prefix.as_deref().unwrap_or("tmp"))
            .suffix(self.suffix.as_deref().unwrap_or_default())
            .rand_bytes(RANDOM_CHARACTERS);
        builder
    }
}

/// The path of a new directory, which the script is to delete.
pub fn mkdtemp(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let temporary: Temporary = arguments::read(arguments)?;
    let parent = temporary.parent(&machine.environment)?;
    let directory = temporary
        .builder()
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in(&parent)
        .map_err(Error::path(parent))?;
    path(directory.keep())
}

/// The file descriptor and the path of a new file, which the script is to close and delete.
pub fn mkstemp(machine: &mut Machine, arguments: &CallArgs) -> Result<MontyObject, Error> {
    let temporary: Temporary = arguments::read(arguments)?;
    let parent = temporary.parent(&machine.environment)?;
    let (file, created) = temporary
        .builder()
        .tempfile_in(&parent)
        .and_then(|file| file.keep().map_err(|error| error.error))
        .map_err(Error::path(parent))?;
    let fd = file.as_raw_fd();
    machine.files.insert(fd, file);
    Ok(MontyObject::tuple([
        MontyObject::int(fd.into()),
        path(created)?,
    ]))
}

fn path(path: PathBuf) -> Result<MontyObject, Error> {
    path.into_os_string()
        .into_string()
        .map(MontyObject::string)
        .map_err(|path| Error::PathEncoding(path.into()))
}
