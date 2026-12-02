//! The JSON file of the repository's packages, read and rewritten in place.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::atomic_write;

/// A repository version that check and update skip, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IgnoredVersion {
    pub reason: String,
    pub version: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageOptions {
    #[serde(default)]
    pub ignore_versions: Vec<IgnoredVersion>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Packages {
    /// Packages wanted explicitly; their dependencies are kept too.
    #[serde(default)]
    aur: BTreeSet<String>,
    /// Packages never updated or pruned.
    #[serde(default)]
    manual: BTreeSet<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(default)]
    package_options: BTreeMap<String, PackageOptions>,
    #[serde(default)]
    packages: Packages,
}

pub struct State {
    path: PathBuf,
    document: Document,
}

impl State {
    /// Reads the file; a missing one is empty.
    pub fn load(path: &Path) -> Result<Self> {
        let document = match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("parsing {}", path.display()))?,
            Err(error) if error.kind() == ErrorKind::NotFound => Document::default(),
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        };
        Ok(Self {
            path: path.to_owned(),
            document,
        })
    }

    fn save(&self) -> Result<()> {
        let mut text = serde_json::to_string_pretty(&self.document)?;
        text.push('\n');
        if let Some(parent) = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        let temp = atomic_write::sibling(".aur-custom-repo-", &self.path)?;
        fs::write(&temp, text).with_context(|| format!("writing {}", temp.display()))?;
        atomic_write::replace(temp, &self.path)
    }

    pub fn aur(&self) -> &BTreeSet<String> {
        &self.document.packages.aur
    }

    pub fn manual(&self) -> &BTreeSet<String> {
        &self.document.packages.manual
    }

    pub fn add_aur(&mut self, name: &str) -> Result<()> {
        if self.document.packages.aur.insert(name.to_owned()) {
            self.save()?;
        }
        Ok(())
    }

    pub fn remove_aur(&mut self, name: &str) -> Result<()> {
        if self.document.packages.aur.remove(name) {
            self.save()?;
        }
        Ok(())
    }

    pub fn add_manual(&mut self, name: &str) -> Result<()> {
        if self.document.packages.manual.insert(name.to_owned()) {
            self.save()?;
        }
        Ok(())
    }

    pub fn remove_manual(&mut self, name: &str) -> Result<()> {
        if self.document.packages.manual.remove(name) {
            self.save()?;
        }
        Ok(())
    }

    /// Ignored versions by package, in package order.
    pub fn package_options(&self) -> &BTreeMap<String, PackageOptions> {
        &self.document.package_options
    }

    /// The entry that ignores `version` of `package`, if any.
    pub fn ignored(&self, package: &str, version: &str) -> Option<&IgnoredVersion> {
        self.document
            .package_options
            .get(package)?
            .ignore_versions
            .iter()
            .find(|entry| entry.version == version)
    }

    /// Ignores a version, replacing any entry for the same version.
    pub fn add_ignored(&mut self, package: &str, ignored: IgnoredVersion) -> Result<()> {
        let options = self
            .document
            .package_options
            .entry(package.to_owned())
            .or_default();
        options
            .ignore_versions
            .retain(|entry| entry.version != ignored.version);
        options.ignore_versions.push(ignored);
        options
            .ignore_versions
            .sort_by(|a, b| a.version.cmp(&b.version));
        self.save()
    }

    /// Stops ignoring one version, or all when `version` is `None`; returns how many were removed.
    pub fn remove_ignored(&mut self, package: &str, version: Option<&str>) -> Result<usize> {
        let Some(options) = self.document.package_options.get_mut(package) else {
            return Ok(0);
        };
        let before = options.ignore_versions.len();
        match version {
            Some(version) => options
                .ignore_versions
                .retain(|entry| entry.version != version),
            None => options.ignore_versions.clear(),
        }
        let removed = before - options.ignore_versions.len();
        if options.ignore_versions.is_empty() {
            self.document.package_options.remove(package);
        }
        if removed > 0 {
            self.save()?;
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{IgnoredVersion, State};

    const FILE: &str = r#"{
  "package_options": {
    "foo": {
      "ignore_versions": [
        {
          "reason": "broken",
          "version": "2-1"
        }
      ]
    }
  },
  "packages": {
    "aur": [
      "bar",
      "foo"
    ],
    "manual": []
  }
}
"#;

    #[test]
    fn round_trips_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repo.json");
        fs::write(&path, FILE).unwrap();
        let mut state = State::load(&path).unwrap();
        assert_eq!(state.ignored("foo", "2-1").unwrap().reason, "broken");
        state.add_manual("baz").unwrap();
        state.remove_manual("baz").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), FILE);
    }

    #[test]
    fn missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = State::load(&dir.path().join("new.json")).unwrap();
        assert!(state.aur().is_empty());
        state.add_aur("foo").unwrap();
        assert!(
            State::load(&dir.path().join("new.json"))
                .unwrap()
                .aur()
                .contains("foo")
        );
    }

    #[test]
    fn rejects_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repo.json");
        fs::write(&path, r#"{"packages": {"aur": [], "other": []}}"#).unwrap();
        assert!(State::load(&path).is_err());
    }

    #[test]
    fn ignores_and_unignores_versions() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = State::load(&dir.path().join("repo.json")).unwrap();
        let ignored = |version: &str| IgnoredVersion {
            version: version.to_owned(),
            reason: "why".to_owned(),
        };
        state.add_ignored("foo", ignored("2")).unwrap();
        state.add_ignored("foo", ignored("1")).unwrap();
        state.add_ignored("foo", ignored("1")).unwrap();
        let versions: Vec<_> = state.package_options()["foo"]
            .ignore_versions
            .iter()
            .map(|entry| entry.version.as_str())
            .collect();
        assert_eq!(versions, ["1", "2"]);
        assert_eq!(state.remove_ignored("foo", Some("1")).unwrap(), 1);
        assert_eq!(state.remove_ignored("foo", None).unwrap(), 1);
        assert!(state.package_options().is_empty());
        assert_eq!(state.remove_ignored("foo", None).unwrap(), 0);
    }
}
