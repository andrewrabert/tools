use std::collections::{BTreeMap, HashMap};
use std::env;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use byte_unit::{Byte, UnitType};
use serde::Serialize;

use crate::tools::file_hash_recorder::config::{JsonStyle, Naming};
use crate::tools::file_hash_recorder::db::Scope;
use crate::tools::file_hash_recorder::record::{ContentKey, FileRecord};

pub type Records = BTreeMap<String, FileRecord>;

pub fn print_json(value: &impl Serialize, style: JsonStyle) -> Result<()> {
    let text = match style {
        JsonStyle::Pretty => serde_json::to_string_pretty(value)?,
        JsonStyle::Compact => serde_json::to_string(value)?,
    };
    println!("{text}");
    Ok(())
}

pub fn size(records: &Records, root: &Path, naming: Naming) -> Result<()> {
    let total: u64 = records
        .values()
        .map(|record| record.fingerprint.stamp.size)
        .sum();
    let shown = match naming {
        Naming::Absolute => root,
        Naming::Relative => {
            let cwd = env::current_dir().context("resolving the current directory")?;
            match root.strip_prefix(cwd) {
                Ok(relative) if relative.as_os_str().is_empty() => Path::new("."),
                Ok(relative) => relative,
                Err(_) => root,
            }
        }
    };
    println!(
        "{total}\t{:.1}\t{}",
        Byte::from_u64(total).get_appropriate_unit(UnitType::Binary),
        shown.display()
    );
    Ok(())
}

/// The groups of two or more names whose records have the same size and hashes, each group
/// and the groups themselves in the order their names are given.
pub fn dupes<'a, N>(records: impl IntoIterator<Item = (N, &'a FileRecord)>) -> Vec<Vec<N>> {
    let mut group_of: HashMap<ContentKey, usize> = HashMap::new();
    let mut groups: Vec<Vec<N>> = Vec::new();
    for (name, record) in records {
        let next = groups.len();
        let group = *group_of
            .entry(record.fingerprint.content_key())
            .or_insert(next);
        if group == next {
            groups.push(Vec::new());
        }
        groups[group].push(name);
    }
    groups.into_iter().filter(|names| names.len() > 1).collect()
}

pub fn renamed(
    records: Records,
    scope: &Scope,
    db_dir: &Path,
    naming: Naming,
) -> Result<BTreeMap<PathBuf, FileRecord>> {
    records
        .into_iter()
        .map(|(name, record)| -> Result<(PathBuf, FileRecord)> {
            let name = Path::new(&name);
            let shown = match (naming, scope) {
                (Naming::Absolute, _) => db_dir.join(name),
                (Naming::Relative, Scope::Under(dir)) => name
                    .strip_prefix(dir)
                    .with_context(|| format!("{} is not under {dir}", name.display()))?
                    .to_path_buf(),
                (Naming::Relative, _) => name.to_path_buf(),
            };
            Ok((shown, record))
        })
        .collect()
}
