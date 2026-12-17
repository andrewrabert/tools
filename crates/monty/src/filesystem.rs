//! What `pathlib`, `os` and `os.path` ask of the files on the machine.

use std::convert::Infallible;
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf, absolute};
use std::time::UNIX_EPOCH;

use monty_types::scan::{EntryInfo, Listing, ScanSource, collect_scan};
use monty_types::{MkdirCallArgs, MontyObject, MontyPath, OsFunctionCall, ScanArgs, stat_result};

use crate::error::Error;

/// How many symlinks in a row are followed, as on Linux.
const MAX_SYMLINKS: u32 = 40;

/// The answer to a call about files, or None if it is about something else.
pub fn answer(call: &OsFunctionCall) -> Option<Result<MontyObject, Error>> {
    Some(match call {
        OsFunctionCall::Exists(path) => Ok(MontyObject::bool(at(path).exists())),
        OsFunctionCall::IsFile(path) => Ok(MontyObject::bool(at(path).is_file())),
        OsFunctionCall::IsDir(path) => Ok(MontyObject::bool(at(path).is_dir())),
        OsFunctionCall::IsSymlink(path) => Ok(MontyObject::bool(at(path).is_symlink())),
        OsFunctionCall::ReadText(path) => read_text(at(path)).map(MontyObject::string),
        OsFunctionCall::ReadBytes(path) => fs::read(at(path))
            .map(MontyObject::bytes)
            .map_err(Error::path(at(path))),
        OsFunctionCall::Stat(path) => fs::metadata(at(path))
            .map(|metadata| stat(&metadata))
            .map_err(Error::path(at(path))),
        OsFunctionCall::Iterdir(path) => list(at(path)),
        OsFunctionCall::Scan(scan) => self::scan(scan),
        OsFunctionCall::Resolve(path) => resolve(at(path)).and_then(python_path),
        OsFunctionCall::Absolute(path) => absolute(at(path))
            .map_err(Error::path(at(path)))
            .and_then(python_path),
        OsFunctionCall::WriteText(write) => fs::write(at(&write.path), &write.data)
            .map(|()| count(write.data.chars().count()))
            .map_err(Error::path(at(&write.path))),
        OsFunctionCall::WriteBytes(write) => fs::write(at(&write.path), &write.data)
            .map(|()| count(write.data.len()))
            .map_err(Error::path(at(&write.path))),
        OsFunctionCall::AppendText(write) => append(at(&write.path), write.data.as_bytes())
            .map(|()| count(write.data.chars().count()))
            .map_err(Error::path(at(&write.path))),
        OsFunctionCall::AppendBytes(write) => append(at(&write.path), &write.data)
            .map(|()| count(write.data.len()))
            .map_err(Error::path(at(&write.path))),
        OsFunctionCall::Mkdir(directory) => done(create(directory), &directory.path),
        OsFunctionCall::Unlink(path) => done(fs::remove_file(at(path)), path),
        OsFunctionCall::Rmdir(path) => done(fs::remove_dir(at(path)), path),
        OsFunctionCall::Rename(rename) => {
            done(fs::rename(at(&rename.src), at(&rename.dst)), &rename.src)
        }
        _ => return None,
    })
}

/// The text of a file, which is UTF-8.
pub fn read_text(path: &Path) -> Result<String, Error> {
    let contents = fs::read(path).map_err(Error::path(path))?;
    String::from_utf8(contents).map_err(|_| Error::TextEncoding(path.to_owned()))
}

/// The path as a `pathlib.Path`.
pub fn python_path(path: PathBuf) -> Result<MontyObject, Error> {
    path.into_os_string()
        .into_string()
        .map(MontyObject::path)
        .map_err(|path| Error::PathEncoding(path.into()))
}

fn at(path: &MontyPath) -> &Path {
    Path::new(path.as_str())
}

fn done(outcome: io::Result<()>, path: &MontyPath) -> Result<MontyObject, Error> {
    outcome
        .map(|()| MontyObject::none())
        .map_err(Error::path(at(path)))
}

fn count(written: usize) -> MontyObject {
    MontyObject::int(i64::try_from(written).unwrap_or(i64::MAX))
}

fn append(path: &Path, contents: &[u8]) -> io::Result<()> {
    File::options()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(contents)
}

fn create(directory: &MkdirCallArgs) -> io::Result<()> {
    let path = at(&directory.path);
    if directory.parents
        && let Some(parent) = path.parent()
    {
        fs::create_dir_all(parent)?;
    }
    match fs::create_dir(path) {
        Err(error)
            if error.kind() == ErrorKind::AlreadyExists && directory.exist_ok && path.is_dir() =>
        {
            Ok(())
        }
        created => created,
    }
}

/// The path with every symlink followed, as far as there is something at it.
fn resolve(path: &Path) -> Result<PathBuf, Error> {
    let mut path = absolute(path).map_err(Error::path(path))?;
    let mut missing = Vec::new();
    let mut followed = 0;
    loop {
        match path.canonicalize() {
            Ok(mut resolved) => {
                resolved.extend(missing.iter().rev());
                return Ok(resolved);
            }
            Err(error) if error.kind() == ErrorKind::NotFound && followed < MAX_SYMLINKS => {}
            Err(error) => return Err(Error::path(path)(error)),
        }
        if let Ok(target) = fs::read_link(&path) {
            followed += 1;
            path = path
                .parent()
                .map_or_else(|| target.clone(), |parent| parent.join(&target));
        } else if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
            missing.push(name.to_owned());
            path = parent.into();
        } else {
            // It ends in "..", after something that does not exist.
            return Ok(path);
        }
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Python has these times as floats"
)]
fn stat(metadata: &Metadata) -> MontyObject {
    let integer = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or_else(|| metadata.mtime() as f64, |time| time.as_secs_f64());
    stat_result(
        metadata.mode().into(),
        integer(metadata.ino()),
        integer(metadata.dev()),
        integer(metadata.nlink()),
        metadata.uid().into(),
        metadata.gid().into(),
        integer(metadata.len()),
        metadata.atime() as f64,
        modified,
        metadata.ctime() as f64,
    )
}

fn list(path: &Path) -> Result<MontyObject, Error> {
    let mut paths = fs::read_dir(path)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<io::Result<Vec<_>>>()
        })
        .map_err(Error::path(path))?;
    paths.sort_unstable();
    Ok(MontyObject::list(
        paths
            .into_iter()
            .map(python_path)
            .collect::<Result<Vec<_>, _>>()?,
    ))
}

fn scan(scan: &ScanArgs) -> Result<MontyObject, Error> {
    let root = at(&scan.path);
    let Ok(reply) = collect_scan(scan, &mut Tree { root });
    reply.map_or_else(
        || Err(Error::path(root)(ErrorKind::NotFound.into())),
        |reply| Ok(reply.into_object()),
    )
}

/// The files beneath a directory, which globs and walks look through.
struct Tree<'a> {
    root: &'a Path,
}

impl ScanSource for Tree<'_> {
    type Error = Infallible;

    fn list(&mut self, directory: &str) -> Result<Option<Listing>, Infallible> {
        let Ok(entries) = fs::read_dir(self.root.join(directory)) else {
            return Ok(None);
        };
        let mut listing: Vec<_> = entries
            .flatten()
            .filter_map(|entry| {
                let info = entry_info(&entry.path())?;
                Some((entry.file_name().into_string().ok()?, info))
            })
            .collect();
        // Scripts cannot sort paths themselves.
        listing.sort_unstable_by(|(name, _), (other, _)| name.cmp(other));
        Ok(Some(listing.into()))
    }

    fn lookup(&mut self, path: &str) -> Result<Option<EntryInfo>, Infallible> {
        Ok(entry_info(&self.root.join(path)))
    }

    /// A script that may do anything may also look at any number of files.
    fn visit(&mut self) -> Result<(), Infallible> {
        Ok(())
    }

    fn charge(&mut self, _bytes: usize) -> Result<(), Infallible> {
        Ok(())
    }
}

fn entry_info(path: &Path) -> Option<EntryInfo> {
    let is_symlink = fs::symlink_metadata(path).ok()?.is_symlink();
    Some(EntryInfo {
        is_dir: path.is_dir(),
        is_file: path.is_file(),
        is_symlink,
    })
}
