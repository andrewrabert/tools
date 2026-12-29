//! File snapshots used by Codex definitions.
use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use walkdir::WalkDir;

use crate::atomic_write;

pub const TREES: [&str; 4] = ["skills", "agents", "rules", "hooks"];
pub const SINGLE_FILES: [&str; 3] = ["AGENTS.md", "AGENTS.override.md", "hooks.json"];

#[derive(Clone, Debug)]
pub struct File {
    pub data: Vec<u8>,
    pub mode: u32,
}

pub type Snapshot = BTreeMap<PathBuf, File>;

impl File {
    pub const fn generated(data: Vec<u8>) -> Self {
        Self { data, mode: 0o600 }
    }

    pub fn read(path: &Path) -> Result<Self> {
        let data = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let mode = fs::metadata(path)?.permissions().mode() & 0o777;
        Ok(Self { data, mode })
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        safe_destination(path)?;
        if self.matches(path)? {
            return Ok(());
        }
        let parent = path.parent().context("file has no parent")?;
        fs::create_dir_all(parent)?;
        let temp = atomic_write::sibling(".codex-config-", path)?;
        fs::set_permissions(&temp, Permissions::from_mode(self.mode & 0o700))?;
        fs::write(&temp, &self.data)?;
        atomic_write::replace(temp, path)
    }

    pub fn matches(&self, path: &Path) -> Result<bool> {
        let Some(data) = optional(path)? else {
            return Ok(false);
        };
        Ok(data == self.data
            && fs::metadata(path)?.permissions().mode() & 0o777 == self.mode & 0o700)
    }
}

pub fn optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

pub fn relative(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_)))
    {
        bail!("expected a nonempty relative file path: {}", path.display());
    }
    Ok(())
}

pub fn safe_destination(path: &Path) -> Result<()> {
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata.is_symlink() => {
                bail!("refusing destination symlink: {}", ancestor.display());
            }
            Ok(metadata) if ancestor == path && !metadata.is_file() => {
                bail!("expected a file: {}", path.display());
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub fn managed_path(path: &Path) -> Result<()> {
    relative(path)?;
    let first = path.components().next().context("empty managed path")?;
    let first = first
        .as_os_str()
        .to_str()
        .context("non-UTF-8 managed path")?;
    if path.components().count() == 1 {
        if SINGLE_FILES.contains(&first)
            || (first.ends_with(".config.toml") && first != ".config.toml")
        {
            return Ok(());
        }
    } else if TREES.contains(&first)
        && !path
            .components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
    {
        return Ok(());
    }
    bail!("not a managed Codex resource path: {}", path.display());
}

pub fn artifacts(root: &Path) -> Result<Snapshot> {
    let mut files = Snapshot::new();
    for name in SINGLE_FILES {
        let path = root.join(name);
        if path.try_exists()? {
            checked_source(root, &path)?;
            files.insert(PathBuf::from(name), File::read(&path)?);
        }
    }
    for name in TREES {
        let directory = root.join(name);
        if !directory.try_exists()? {
            continue;
        }
        if !directory.is_dir() {
            bail!("expected directory: {}", directory.display());
        }
        for entry in WalkDir::new(&directory)
            .follow_links(true)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        {
            let entry = entry?;
            checked_source(root, entry.path())?;
            if entry.file_type().is_dir() {
                continue;
            }
            if !entry.file_type().is_file() {
                bail!("expected regular file: {}", entry.path().display());
            }
            let relative = entry.path().strip_prefix(root)?.to_owned();
            managed_path(&relative)?;
            files.insert(relative, File::read(entry.path())?);
        }
    }
    Ok(files)
}

pub fn checked_source(root: &Path, path: &Path) -> Result<()> {
    if !fs::canonicalize(path)?.starts_with(fs::canonicalize(root)?) {
        bail!("source symlink escapes definition: {}", path.display());
    }
    Ok(())
}

pub fn toml_file(path: &Path) -> Result<toml::Table> {
    let Some(bytes) = optional(path)? else {
        return Ok(toml::Table::new());
    };
    toml::from_str(std::str::from_utf8(&bytes)?)
        .with_context(|| format!("invalid TOML: {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_owner_only_preserves_executable_bit_and_skips_unchanged_files() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("hook.sh");
        let file = File {
            data: b"#!/bin/sh\n".to_vec(),
            mode: 0o755,
        };
        file.write(&path).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        file.write(&path).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
        fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
        assert!(!file.matches(&path).unwrap());
        file.write(&path).unwrap();
        assert!(file.matches(&path).unwrap());
    }
}
