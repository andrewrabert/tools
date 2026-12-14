//! The TOML file of the repository's packages, read and rewritten in place.
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde::{Deserialize, Serialize};

use crate::{atomic_write, yaml};

/// A version of a repository package that check and update skip, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ignore {
    pub package: String,
    pub version: String,
    pub reason: String,
}

/// The `--config` file, in TOML: the repository's packages. add, remove and ignore rewrite it,
/// and a missing one is empty.
#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Document {
    /// Packages wanted explicitly; their dependencies are kept too.
    #[serde(default)]
    aur: BTreeSet<String>,
    /// Packages never updated or pruned.
    #[serde(default)]
    manual: BTreeSet<String>,
    /// Sorted by package, then version.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ignore: Vec<Ignore>,
}

pub fn docs() -> Result<String> {
    let schema = SchemaSettings::default()
        .with(|settings| {
            settings.inline_subschemas = true;
            settings.meta_schema = None;
        })
        .into_generator()
        .into_root_schema_for::<Document>();
    let description = schema
        .get("description")
        .and_then(|description| description.as_str())
        .unwrap_or_default();
    Ok(format!(
        "{description}\n\nThe JSON Schema of the --config file:\n\n{}",
        yaml::dump(&schema)?
    ))
}

pub struct State {
    path: PathBuf,
    document: Document,
}

impl State {
    /// Reads the file; a missing one is empty.
    pub fn load(path: &Path) -> Result<Self> {
        let document = match fs::read_to_string(path) {
            Ok(text) => {
                toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Document::default(),
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        };
        let mut seen = BTreeSet::new();
        for entry in &document.ignore {
            if !seen.insert((&entry.package, &entry.version)) {
                bail!(
                    "{}: {} {} is ignored more than once",
                    path.display(),
                    entry.package,
                    entry.version
                );
            }
        }
        Ok(Self {
            path: path.to_owned(),
            document,
        })
    }

    fn save(&self) -> Result<()> {
        let text = toml::to_string_pretty(&self.document)?;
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

    pub const fn aur(&self) -> &BTreeSet<String> {
        &self.document.aur
    }

    pub const fn manual(&self) -> &BTreeSet<String> {
        &self.document.manual
    }

    pub fn add_aur(&mut self, name: &str) -> Result<()> {
        if self.document.aur.insert(name.to_owned()) {
            self.save()?;
        }
        Ok(())
    }

    pub fn remove_aur(&mut self, name: &str) -> Result<()> {
        if self.document.aur.remove(name) {
            self.save()?;
        }
        Ok(())
    }

    pub fn add_manual(&mut self, name: &str) -> Result<()> {
        if self.document.manual.insert(name.to_owned()) {
            self.save()?;
        }
        Ok(())
    }

    pub fn remove_manual(&mut self, name: &str) -> Result<()> {
        if self.document.manual.remove(name) {
            self.save()?;
        }
        Ok(())
    }

    /// Ignored versions, by package then version.
    pub fn ignores(&self) -> &[Ignore] {
        &self.document.ignore
    }

    /// The entry that ignores `version` of `package`, if any.
    pub fn ignored(&self, package: &str, version: &str) -> Option<&Ignore> {
        self.document
            .ignore
            .iter()
            .find(|entry| entry.package == package && entry.version == version)
    }

    /// Ignores a version, replacing any entry for the same package and version.
    pub fn add_ignored(&mut self, ignored: Ignore) -> Result<()> {
        let entries = &mut self.document.ignore;
        entries.retain(|entry| {
            !(entry.package == ignored.package && entry.version == ignored.version)
        });
        entries.push(ignored);
        entries.sort_by(|a, b| (&a.package, &a.version).cmp(&(&b.package, &b.version)));
        self.save()
    }

    /// Stops ignoring one version of `package`, or all when `version` is `None`; returns how many were removed.
    pub fn remove_ignored(&mut self, package: &str, version: Option<&str>) -> Result<usize> {
        let before = self.document.ignore.len();
        self.document.ignore.retain(|entry| {
            entry.package != package || version.is_some_and(|version| entry.version != version)
        });
        let removed = before - self.document.ignore.len();
        if removed > 0 {
            self.save()?;
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{Ignore, State};

    const FILE: &str = r#"aur = [
    "bar",
    "foo",
]
manual = []

[[ignore]]
package = "foo"
version = "2-1"
reason = "broken"
"#;

    #[test]
    fn round_trips_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repo.toml");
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
        let mut state = State::load(&dir.path().join("new.toml")).unwrap();
        assert!(state.aur().is_empty());
        state.add_aur("foo").unwrap();
        assert!(
            State::load(&dir.path().join("new.toml"))
                .unwrap()
                .aur()
                .contains("foo")
        );
    }

    #[test]
    fn rejects_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repo.toml");
        fs::write(&path, "aur = []\nother = []\n").unwrap();
        assert!(State::load(&path).is_err());
    }

    #[test]
    fn ignores_and_unignores_versions() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = State::load(&dir.path().join("repo.toml")).unwrap();
        let ignored = |version: &str| Ignore {
            package: "foo".to_owned(),
            version: version.to_owned(),
            reason: "why".to_owned(),
        };
        state.add_ignored(ignored("2")).unwrap();
        state.add_ignored(ignored("1")).unwrap();
        state.add_ignored(ignored("1")).unwrap();
        let versions: Vec<_> = state
            .ignores()
            .iter()
            .map(|entry| entry.version.as_str())
            .collect();
        assert_eq!(versions, ["1", "2"]);
        assert_eq!(state.remove_ignored("foo", Some("1")).unwrap(), 1);
        assert_eq!(state.remove_ignored("foo", None).unwrap(), 1);
        assert_eq!(state.ignores(), []);
        assert_eq!(state.remove_ignored("foo", None).unwrap(), 0);
    }

    #[test]
    fn rejects_duplicate_ignores() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repo.toml");
        let entry = "[[ignore]]\npackage = \"foo\"\nversion = \"1\"\nreason = \"x\"\n";
        fs::write(&path, format!("{entry}{entry}")).unwrap();
        assert!(State::load(&path).is_err());
    }

    #[test]
    fn sorts_ignores_by_package_then_version() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = State::load(&dir.path().join("repo.toml")).unwrap();
        for (package, version) in [("b", "1"), ("a", "2"), ("a", "1")] {
            state
                .add_ignored(Ignore {
                    package: package.to_owned(),
                    version: version.to_owned(),
                    reason: "why".to_owned(),
                })
                .unwrap();
        }
        let keys: Vec<_> = state
            .ignores()
            .iter()
            .map(|entry| (entry.package.as_str(), entry.version.as_str()))
            .collect();
        assert_eq!(keys, [("a", "1"), ("a", "2"), ("b", "1")]);
        assert_eq!(state.remove_ignored("a", None).unwrap(), 2);
        assert_eq!(state.ignores().len(), 1);
    }
}
