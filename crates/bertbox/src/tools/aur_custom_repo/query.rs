//! Read-only reports on the repository.
use std::collections::BTreeSet;
use std::io::{self, Write};

use anyhow::Result;
use serde_json::{Map, Value, json};

use crate::tools::aur_custom_repo::alpm::Db;
use crate::tools::aur_custom_repo::cli::ListArgs;
use crate::tools::aur_custom_repo::repo::Repo;
use crate::tools::aur_custom_repo::update::dependents;

pub fn list(repo: &Repo, args: &ListArgs) -> Result<()> {
    let db = repo.db()?;
    let mut out = io::stdout().lock();
    if !args.depends_on.is_empty() {
        for pkgbase in dependents(&db, &args.depends_on) {
            writeln!(out, "{pkgbase}")?;
        }
    } else if args.orphans {
        for package in repo.orphans(&db) {
            writeln!(out, "{package}")?;
        }
    } else if args.json {
        let names: BTreeSet<&str> = if args.all {
            db.packages().map(|package| package.name.as_str()).collect()
        } else {
            repo.state.aur().iter().map(String::as_str).collect()
        };
        let mut result = Map::new();
        for name in names {
            let Some(package) = db.get(name) else {
                continue;
            };
            let mut info = Map::new();
            for (key, deps) in [
                ("depends", &package.depends),
                ("optdepends", &package.optdepends),
                ("makedepends", &package.makedepends),
            ] {
                // Only dependencies that are in the repository.
                let mut in_repo: Vec<&str> = deps
                    .iter()
                    .map(String::as_str)
                    .filter(|dep| db.contains(dep))
                    .collect();
                in_repo.sort_unstable();
                if !in_repo.is_empty() {
                    info.insert(key.to_owned(), json!(in_repo));
                }
            }
            result.insert(name.to_owned(), Value::Object(info));
        }
        writeln!(out, "{}", serde_json::to_string_pretty(&result)?)?;
    } else {
        for package in db.packages() {
            writeln!(out, "{}", package.name)?;
        }
    }
    Ok(())
}

pub fn show_deps(repo: &Repo, packages: &[String]) -> Result<()> {
    let db = repo.db()?;
    let names: BTreeSet<&str> = if packages.is_empty() {
        db.packages().map(|package| package.name.as_str()).collect()
    } else {
        packages.iter().map(String::as_str).collect()
    };
    let mut out = io::stdout().lock();
    if names.is_empty() {
        writeln!(out, "{{}}")?;
        return Ok(());
    }
    let mut found = Map::new();
    for name in names {
        if let Some(package) = db.get(name) {
            found.insert(
                name.to_owned(),
                json!({"required": package.depends, "optional": package.optdepends}),
            );
        }
    }
    writeln!(
        out,
        "{}",
        serde_json::to_string_pretty(&json!({"packages": found}))?
    )?;
    Ok(())
}

/// Reports run-time dependencies that neither the repository nor the official ones satisfy;
/// returns whether all are satisfied.
pub fn check_deps(repo: &Repo) -> Result<bool> {
    let db = repo.db()?;
    let official = Db::official()?;
    let satisfied =
        |dep: &str| db.satisfies(dep) || official.iter().any(|other| other.satisfies(dep));
    let unsatisfied: Vec<(&str, BTreeSet<&str>)> = db
        .packages()
        .map(|package| {
            let missing = package
                .depends
                .iter()
                .map(String::as_str)
                .filter(|dep| !satisfied(dep))
                .collect::<BTreeSet<_>>();
            (package.name.as_str(), missing)
        })
        .filter(|(_, missing)| !missing.is_empty())
        .collect();
    let mut out = io::stdout().lock();
    if unsatisfied.is_empty() {
        writeln!(out, "All dependencies are satisfied")?;
        return Ok(true);
    }
    writeln!(out, "Packages with unsatisfied dependencies:")?;
    for (package, missing) in unsatisfied {
        writeln!(out, "\n{package}:")?;
        for dep in missing {
            writeln!(out, "  - {dep}")?;
        }
    }
    Ok(false)
}
