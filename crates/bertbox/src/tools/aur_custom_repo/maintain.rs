//! Adding, removing, pruning and signing packages.
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::tools::aur_custom_repo::alpm::{Db, package_file_base};
use crate::tools::aur_custom_repo::cli::AddArgs;
use crate::tools::aur_custom_repo::log::{debug, error, info, warning};
use crate::tools::aur_custom_repo::repo::{self, Repo, remove_tree, signature_path};

pub fn add(repo: &mut Repo, args: &AddArgs) -> Result<()> {
    repo.sign_database()?;
    repo.pacsync()?;

    let db = repo.db()?;
    let mut to_build: Vec<&str> = Vec::new();
    let mut added_files = 0;
    let mut already_present = Vec::new();
    let mut reclassified = Vec::new();

    for package in &args.packages {
        let path = Path::new(package);
        let looks_like_file = package.contains('/')
            || [".pkg.tar.zst", ".pkg.tar.xz", ".pkg.tar.gz"]
                .iter()
                .any(|suffix| package.ends_with(suffix));
        if path.is_file() {
            // Parse the package before adding it, so one the repository can't read stays out.
            let base = match package_file_base(path) {
                Ok(base) => base,
                Err(err) => {
                    error!("Failed to load package file {package}: {err:#}");
                    continue;
                }
            };
            let Some(filename) = path.file_name() else {
                continue;
            };
            run_sudo_cp(path, &repo.settings.directory)?;
            repo.repo_add(path)?;
            repo.sign(&repo.settings.directory.join(filename))?;
            added_files += 1;
            if args.reason.asexplicit {
                repo.state.add_aur(&base)?;
            } else if args.reason.asdeps {
                repo.state.remove_aur(&base)?;
            }
            if args.manual {
                repo.state.add_manual(&base)?;
            } else if args.nomanual {
                repo.state.remove_manual(&base)?;
            } else if !db.has_base(&base) {
                // A new package file is manual unless told otherwise.
                repo.state.add_manual(&base)?;
            }
        } else if looks_like_file {
            error!("Package file not found: {package}");
        } else if db.contains(package) {
            let mut changed = false;
            let in_aur = repo.state.aur().contains(package);
            if args.reason.asexplicit && !in_aur {
                repo.state.add_aur(package)?;
                reclassified.push((package.as_str(), "dependency", "explicit"));
                changed = true;
            } else if args.reason.asdeps && in_aur {
                repo.state.remove_aur(package)?;
                reclassified.push((package.as_str(), "explicit", "dependency"));
                changed = true;
            }
            let in_manual = repo.state.manual().contains(package);
            if args.manual && !in_manual {
                repo.state.add_manual(package)?;
                changed = true;
            } else if args.nomanual && in_manual {
                repo.state.remove_manual(package)?;
                changed = true;
            }
            if !changed {
                already_present.push(package.as_str());
            }
        } else {
            // aur sync builds the dependencies; makepkg checks provides.
            to_build.push(package);
            if !args.reason.asdeps {
                repo.state.add_aur(package)?;
            }
            if args.manual {
                repo.state.add_manual(package)?;
            }
        }
    }

    if !to_build.is_empty() {
        to_build.sort_unstable();
        to_build.dedup();
        repo.aur_sync(&to_build, args.makepkg, None)?;
    }

    report_existing(&mut reclassified, &mut already_present);

    if !to_build.is_empty() || added_files > 0 {
        repo.finish()?;
    } else if !reclassified.is_empty() {
        info!("Configuration updated (no repository sync needed)");
    } else if !already_present.is_empty() {
        info!("No new packages to add.");
    }

    if args.rm {
        for package in &args.packages {
            let path = Path::new(package);
            if path.is_file() {
                fs::remove_file(path).with_context(|| format!("removing {package}"))?;
            }
        }
    }
    Ok(())
}

fn run_sudo_cp(path: &Path, directory: &Path) -> Result<()> {
    repo::run(
        Command::new("sudo")
            .arg("cp")
            .arg("--")
            .arg(path)
            .arg(directory),
    )
}

/// The package files of the given repository packages, readable or not.
fn files_to_delete<'a>(
    repo: &Repo,
    db: &Db,
    packages: impl IntoIterator<Item = &'a String>,
) -> Result<Vec<String>> {
    let mut filenames = Vec::new();
    for package in packages {
        if let Some(found) = db.get(package) {
            filenames.push(found.filename.clone());
        } else if let Some(entry) = db.unreadable().get(package) {
            for path in repo.files_of(entry)? {
                if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                    filenames.push(name.to_owned());
                }
            }
        }
    }
    Ok(filenames)
}

/// Removes packages from the database, the directory, the config and the aurutils cache.
pub fn remove(repo: &mut Repo, packages: &[String]) -> Result<()> {
    let db = repo.db()?;
    let to_remove: BTreeSet<&String> = packages
        .iter()
        .filter(|package| db.contains(package) || db.unreadable().contains_key(*package))
        .collect();
    if !to_remove.is_empty() {
        info!("Removing {} package(s):", to_remove.len());
        for package in &to_remove {
            info!("  - {package}");
        }
        for package in &to_remove {
            repo.state.remove_aur(package)?;
            repo.state.remove_manual(package)?;
        }
        let filenames = files_to_delete(repo, &db, to_remove.iter().copied())?;
        if !repo.repo_remove(to_remove.iter().copied())? {
            warning!("repo-remove failed, continuing with cleanup");
        }
        for filename in &filenames {
            repo.delete_package_file(filename)?;
        }
        for package in &to_remove {
            repo.delete_clone(package)?;
        }
    }
    repo.finish()
}

/// Removes orphaned and unreadable packages, stray package files and unneeded aurutils clones.
pub fn prune(repo: &Repo, dry_run: bool) -> Result<()> {
    let db = repo.db()?;
    let verb = if dry_run { "Would remove" } else { "Removing" };
    let orphans = repo.orphans(&db);
    if !orphans.is_empty() {
        info!("{verb} {} packages not in config:", orphans.len());
        for package in &orphans {
            info!("  - {package}");
        }
    }
    // Manual packages are never pruned, even when the repository can't read them.
    let (kept, unreadable): (BTreeSet<&String>, BTreeSet<&String>) = db
        .unreadable()
        .keys()
        .partition(|name| repo.state.manual().contains(*name));
    if !unreadable.is_empty() {
        info!("{verb} {} unreadable packages:", unreadable.len());
        for package in &unreadable {
            info!("  - {package}");
        }
    }
    for package in &kept {
        warning!("Keeping unreadable manual package {package}; remove it to drop it");
    }
    let to_remove: BTreeSet<&String> = orphans.iter().chain(unreadable).collect();
    if to_remove.is_empty() {
        info!("No packages to prune");
    } else if !dry_run {
        let filenames = files_to_delete(repo, &db, to_remove.iter().copied())?;
        repo.repo_remove(to_remove.iter().copied())?;
        for filename in &filenames {
            repo.delete_package_file(filename)?;
        }
        for package in &to_remove {
            repo.delete_clone(package)?;
        }
    }

    // Files of unreadable packages are dealt with above, not as unknown files.
    let unreadable_files = files_to_delete(repo, &db, db.unreadable().keys())?;
    let known: BTreeSet<&str> = db
        .packages()
        .map(|package| package.filename.as_str())
        .chain(unreadable_files.iter().map(String::as_str))
        .collect();
    let unknown: Vec<_> = repo
        .package_files()?
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| !known.contains(name))
        })
        .collect();
    if !unknown.is_empty() {
        let verb = if dry_run { "Would remove" } else { "Removing" };
        info!("{verb} {} unknown files:", unknown.len());
        for path in &unknown {
            info!(
                "  - {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            );
            if !dry_run {
                fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
                let signature = signature_path(path);
                if signature.exists() {
                    fs::remove_file(&signature)
                        .with_context(|| format!("removing {}", signature.display()))?;
                }
            }
        }
    }

    if dry_run {
        return Ok(());
    }

    let needed = repo.needed(&repo.db()?);
    for clone in repo.clones()? {
        let name = clone.file_name().unwrap_or_default().to_string_lossy();
        if !needed.contains(name.as_ref()) {
            debug!("Clearing cache for {name}");
            remove_tree(&clone)?;
        }
    }
    repo.clean_clones()?;
    repo.finish_with_paccache()
}

/// Signs package files without a signature, or all with `all`, then the database.
pub fn sign(repo: &Repo, all: bool) -> Result<()> {
    let mut signed = 0;
    for path in repo.package_files()? {
        if all || !signature_path(&path).exists() {
            info!(
                "Signing {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            );
            repo.sign(&path)?;
            signed += 1;
        }
    }
    if signed > 0 {
        info!("Signed {signed} package(s)");
    } else {
        info!("All packages already signed");
    }
    info!("Signing database");
    repo.sign_database()?;
    repo.publish_if_remote()
}

fn report_existing(reclassified: &mut [(&str, &str, &str)], already_present: &mut [&str]) {
    if !reclassified.is_empty() {
        reclassified.sort_unstable();
        info!("Reclassified {} package(s):", reclassified.len());
        for (package, from, to) in reclassified.iter() {
            info!("  - {package}: {from} → {to}");
        }
    }
    if !already_present.is_empty() {
        already_present.sort_unstable();
        info!(
            "Skipping {} package(s) already in repository:",
            already_present.len()
        );
        for package in already_present.iter() {
            info!("  - {package}");
        }
    }
}
