//! Paths that are correct by construction.
use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

/// A relative path whose components are all plain names: never absolute, never `.` or `..`,
/// and never containing NUL. Joined onto a directory, it always stays below that directory
/// (symlinks aside). The empty path is the directory itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RelativePath(PathBuf);

impl RelativePath {
    /// Splits on `/`, drops empty and `.` parts, and rejects `..` and NUL.
    pub fn parse(path: &str) -> Result<Self> {
        let mut out = PathBuf::new();
        for part in path.split('/') {
            match part {
                "" | "." => continue,
                ".." => bail!("\"..\" is not allowed in {path:?}"),
                _ if part.contains('\0') => bail!("NUL in path component {part:?}"),
                _ => out.push(part),
            }
        }
        Ok(Self(out))
    }

    pub fn join(mut self, other: &Self) -> Self {
        self.0.push(&other.0);
        self
    }
}

impl AsRef<Path> for RelativePath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl fmt::Display for RelativePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.as_os_str().is_empty() {
            return f.write_str(".");
        }
        write!(f, "{}", self.0.display())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Component;

    use super::*;

    fn parsed(path: &str) -> String {
        RelativePath::parse(path).unwrap().to_string()
    }

    #[test]
    fn empty_is_the_current_directory() {
        assert_eq!(parsed(""), ".");
        assert_eq!(parsed("/"), ".");
        assert_eq!(parsed("./."), ".");
    }

    #[test]
    fn leading_slash_empty_and_dot_parts_are_dropped() {
        assert_eq!(parsed("/etc/passwd"), "etc/passwd");
        assert_eq!(parsed("a//b/./c/"), "a/b/c");
    }

    #[test]
    fn other_names_are_kept_as_is() {
        assert_eq!(parsed("my-repo/#248"), "my-repo/#248");
        assert_eq!(parsed(" x /~/a:b"), " x /~/a:b");
    }

    #[test]
    fn parent_and_nul_are_refused() {
        for path in ["..", "../x", "a/../b", "a/..", "a\0b"] {
            assert!(RelativePath::parse(path).is_err(), "{path:?}");
        }
    }

    #[test]
    fn join_appends() {
        let a = RelativePath::parse("my-repo").unwrap();
        let b = RelativePath::parse("#248").unwrap();
        assert_eq!(a.join(&b).to_string(), "my-repo/#248");
        let empty = RelativePath::default();
        assert_eq!(empty.clone().join(&empty).to_string(), ".");
    }

    #[test]
    fn every_component_is_a_plain_name() {
        for path in ["", "/", "//a/./b/", " x / y ", "my-repo/#248", "~/a", "a:b"] {
            let relative = RelativePath::parse(path).unwrap();
            assert!(
                AsRef::<Path>::as_ref(&relative)
                    .components()
                    .all(|component| matches!(component, Component::Normal(_))),
                "{path:?} -> {relative:?}"
            );
        }
    }
}
