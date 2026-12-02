//! Checking for, building and rebuilding newer package versions.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::process::Command;
use std::str::FromStr;

use alpm_srcinfo::SourceInfoV1;
use alpm_types::{FullVersion, SystemArchitecture};
use anyhow::{Context, Result};

use crate::tools::aur_custom_repo::alpm::{Db, relation_name};
use crate::tools::aur_custom_repo::cli::MakepkgFlags;
use crate::tools::aur_custom_repo::log::{self, debug, error, info, warning};
use crate::tools::aur_custom_repo::maintain;
use crate::tools::aur_custom_repo::repo::{self, Repo};

const VCS_SUFFIXES: [&str; 6] = ["-git", "-svn", "-hg", "-bzr", "-cvs", "-darcs"];

/// Dependencies of a pkgbase's packages, as the names that satisfy them.
#[derive(Debug, Default, PartialEq)]
struct SrcDeps {
    depends: Vec<String>,
    optdepends: Vec<String>,
    makedepends: Vec<String>,
}

impl SrcDeps {
    /// The dependencies of every package of `info` built for this machine's architecture.
    fn of(info: &SourceInfoV1) -> Result<Self> {
        let architecture = SystemArchitecture::from_str(std::env::consts::ARCH)
            .with_context(|| format!("unknown architecture {}", std::env::consts::ARCH))?;
        let mut deps = Self::default();
        for package in info.packages_for_architecture(architecture) {
            deps.depends
                .extend(package.dependencies.iter().map(relation_name));
            deps.optdepends.extend(
                package
                    .optional_dependencies
                    .iter()
                    .map(|dep| dep.name().to_string()),
            );
            deps.makedepends.extend(
                package
                    .make_dependencies
                    .iter()
                    .map(|dep| dep.name.to_string()),
            );
        }
        Ok(deps)
    }
}

/// A pkgbase whose AUR version is newer than the repository's.
struct Update {
    current: FullVersion,
    new: FullVersion,
    vcs: bool,
    /// The new version's dependencies.
    deps: SrcDeps,
}

fn is_vcs(pkgbase: &str) -> bool {
    VCS_SUFFIXES.iter().any(|suffix| pkgbase.ends_with(suffix))
}

/// What to do with requested names that the repository doesn't know.
#[derive(Clone, Copy)]
enum Unknown {
    /// Warn and leave them out.
    Skip,
    /// Warn and take them as pkgbases, so a package the repository can't read can be rebuilt.
    Keep,
}

/// The pkgbases that the given package names or pkgbases belong to, or all but manual ones.
fn resolve_pkgbases(
    repo: &Repo,
    db: &Db,
    packages: &[String],
    unknown: Unknown,
) -> BTreeSet<String> {
    if packages.is_empty() {
        return db
            .packages()
            .map(|package| package.base.clone())
            .filter(|base| !repo.state.manual().contains(base))
            .collect();
    }
    let mut pkgbases = BTreeSet::new();
    let mut missing = BTreeSet::new();
    for package in packages {
        if let Some(found) = db.get(package) {
            pkgbases.insert(found.base.clone());
        } else if db.has_base(package) {
            pkgbases.insert(package.clone());
        } else {
            missing.insert(package);
        }
    }
    if !missing.is_empty() {
        match unknown {
            Unknown::Skip => warning!("{} package(s) not in repository:", missing.len()),
            Unknown::Keep => warning!(
                "{} package(s) not in repository, taken as pkgbases:",
                missing.len()
            ),
        }
        for package in missing {
            warning!("  - {package}");
            if let Unknown::Keep = unknown {
                pkgbases.insert(package.clone());
            }
        }
    }
    pkgbases
}

/// The .SRCINFO of a clone, if it has one that parses.
fn read_srcinfo(clone: &Path) -> Option<SourceInfoV1> {
    let path = clone.join(".SRCINFO");
    if !path.exists() {
        return None;
    }
    SourceInfoV1::from_file(&path)
        .inspect_err(|err| warning!("Skipping {}: {err}", path.display()))
        .ok()
}

/// Runs a VCS package's pkgver() and returns the source info makepkg then prints.
fn vcs_srcinfo(repo: &Repo, pkgbase: &str) -> Result<Option<SourceInfoV1>> {
    if !repo.aur_fetch(pkgbase)? {
        return Ok(None);
    }
    let clone = repo.aur_cache.join(pkgbase);
    // -o downloads and extracts sources and runs pkgver(); -d skips dependency checks.
    if !repo::output(Command::new("makepkg").arg("-od").current_dir(&clone))?
        .status
        .success()
    {
        return Ok(None);
    }
    let output = repo::output(
        Command::new("makepkg")
            .arg("--printsrcinfo")
            .current_dir(&clone),
    )?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(SourceInfoV1::from_string(&text)
        .inspect_err(|err| warning!("Skipping the source info of {pkgbase}: {err}"))
        .ok())
}

/// Finds the pkgbases with a newer AUR version, skipping ignored versions.
fn check_updates(
    repo: &Repo,
    db: &Db,
    pkgbases: &BTreeSet<String>,
) -> Result<BTreeMap<String, Update>> {
    let mut updates = BTreeMap::new();
    let total = pkgbases.len();
    for (index, pkgbase) in pkgbases.iter().enumerate() {
        debug!("[{}/{total}] Checking {pkgbase}", index + 1);
        let Some(current) = db.base_version(pkgbase) else {
            continue;
        };
        // Ignored versions are never updated; with --verbose they're still compared and reported.
        let ignored = repo.state.ignored(pkgbase, &current.to_string());
        if ignored.is_some() && !log::verbose() {
            continue;
        }
        let vcs = is_vcs(pkgbase);
        let info = if vcs {
            let Some(info) = vcs_srcinfo(repo, pkgbase)? else {
                warning!("Could not determine VCS version for {pkgbase}, skipping");
                continue;
            };
            info
        } else {
            if !repo.aur_fetch(pkgbase)? {
                error!("Failed to fetch {pkgbase}");
                continue;
            }
            let Some(info) = read_srcinfo(&repo.aur_cache.join(pkgbase)) else {
                continue;
            };
            info
        };
        let new = info.base.version.clone();
        if vcs {
            // VCS versions have no meaningful order: any change is an update.
            if new == *current {
                debug!("  {pkgbase}: up to date ({current})");
                continue;
            }
        } else {
            match new.cmp(current) {
                std::cmp::Ordering::Less => {
                    let reason = ignored
                        .map(|ignored| format!(" (ignored: {})", ignored.reason))
                        .unwrap_or_default();
                    warning!(
                        "  {pkgbase}: AUR version {new} is older than repo version {current}{reason}"
                    );
                    continue;
                }
                std::cmp::Ordering::Equal => continue,
                std::cmp::Ordering::Greater => {}
            }
        }
        if let Some(ignored) = ignored {
            warning!(
                "  {pkgbase}: {current} -> {new} (ignored: {})",
                ignored.reason
            );
            continue;
        }
        debug!("  {pkgbase}: {current} -> {new}");
        updates.insert(
            pkgbase.clone(),
            Update {
                current: current.clone(),
                new,
                vcs,
                deps: SrcDeps::of(&info)?,
            },
        );
    }
    Ok(updates)
}

/// The run-time and optional dependencies of `name`: from its update when there is one, else the repository.
fn runtime_deps<'a>(
    name: &str,
    db: &'a Db,
    updates: &'a BTreeMap<String, Update>,
) -> Option<Vec<&'a str>> {
    if let Some(deps) = updates.get(name).map(|update| &update.deps) {
        return Some(
            deps.depends
                .iter()
                .chain(&deps.optdepends)
                .map(String::as_str)
                .collect(),
        );
    }
    db.get(name)
        .map(|package| package.runtime_depends().collect())
}

/// The package names the config will need once the updates are built.
fn needed_after(repo: &Repo, db: &Db, updates: &BTreeMap<String, Update>) -> BTreeSet<String> {
    let mut needed = repo.state.aur().clone();
    let mut pending: Vec<String> = needed.iter().cloned().collect();
    while let Some(name) = pending.pop() {
        let deps: Vec<&str> = match updates.get(&name).map(|update| &update.deps) {
            Some(deps) => deps
                .depends
                .iter()
                .chain(&deps.optdepends)
                .chain(&deps.makedepends)
                .map(String::as_str)
                .collect(),
            None => match db.get(&name) {
                Some(package) => package.all_depends().collect(),
                None => continue,
            },
        };
        for dep in deps {
            if needed.insert(dep.to_owned()) {
                pending.push(dep.to_owned());
            }
        }
    }
    needed
}

/// Orders packages so that dependencies build before the packages that need them.
fn sort_by_depth(
    repo: &Repo,
    db: &Db,
    packages: &BTreeSet<String>,
    updates: &BTreeMap<String, Update>,
) -> Vec<String> {
    struct Depths<'a> {
        repo: &'a Repo,
        db: &'a Db,
        packages: &'a BTreeSet<String>,
        updates: &'a BTreeMap<String, Update>,
        memo: HashMap<String, usize>,
    }

    impl Depths<'_> {
        /// How many packages up the longest chain of dependents of `package` is.
        fn depth(&mut self, package: &str, path: &mut Vec<String>) -> usize {
            if path.iter().any(|seen| seen == package) {
                return 0;
            }
            if let Some(&depth) = self.memo.get(package) {
                return depth;
            }
            if self.repo.state.aur().contains(package) {
                self.memo.insert(package.to_owned(), 0);
                return 0;
            }
            path.push(package.to_owned());
            let mut depth = 0;
            for parent in self.packages {
                let Some(deps) = runtime_deps(parent, self.db, self.updates) else {
                    continue;
                };
                if deps.contains(&package) {
                    depth = depth.max(self.depth(parent, &mut path.clone()) + 1);
                }
            }
            path.pop();
            self.memo.insert(package.to_owned(), depth);
            depth
        }
    }

    let mut depths = Depths {
        repo,
        db,
        packages,
        updates,
        memo: HashMap::new(),
    };
    let mut sorted: Vec<(usize, &String)> = packages
        .iter()
        .map(|package| (depths.depth(package, &mut Vec::new()), package))
        .collect();
    sorted.sort_by(|(depth_a, a), (depth_b, b)| depth_b.cmp(depth_a).then(a.cmp(b)));
    sorted
        .into_iter()
        .map(|(_, package)| package.clone())
        .collect()
}

/// Builds packages in order, skipping those that depend on a failed one.
fn build(
    repo: &Repo,
    db: &Db,
    sorted: &[String],
    updates: &BTreeMap<String, Update>,
    makepkg: MakepkgFlags,
) -> Result<(BTreeSet<String>, Vec<String>)> {
    let mut failed = BTreeSet::new();
    let mut skipped = Vec::new();
    let is_vcs_update = |package: &String| updates.get(package).is_some_and(|update| update.vcs);
    let (vcs, non_vcs): (Vec<&String>, Vec<&String>) =
        sorted.iter().partition(|package| is_vcs_update(package));

    for (packages, kind) in [(non_vcs, "non-VCS"), (vcs, "VCS")] {
        if packages.is_empty() {
            continue;
        }
        info!("Building {} {kind} package(s)...", packages.len());
        for package in packages {
            let depends_on_failed = db
                .get(package)
                .is_some_and(|found| found.runtime_depends().any(|dep| failed.contains(dep)));
            if depends_on_failed {
                warning!("  Skipping {package} (depends on failed package)");
                skipped.push(package.clone());
                continue;
            }
            debug!("  Building {package}...");
            let success = if is_vcs_update(package) {
                repo.aur_build(&repo.aur_cache.join(package), makepkg, false)?
            } else {
                repo.aur_sync(&[package], makepkg, Some(&repo.aur_cache))?
            };
            if !success {
                error!("  Failed to build {package}");
                failed.insert(package.clone());
            }
        }
    }
    Ok((failed, skipped))
}

/// Prints out-of-date pkgbases without building anything.
pub fn check(repo: &Repo, packages: &[String]) -> Result<()> {
    repo.pacsync()?;
    repo.create_aur_cache()?;
    let db = repo.db()?;
    let updates = check_updates(
        repo,
        &db,
        &resolve_pkgbases(repo, &db, packages, Unknown::Skip),
    )?;
    if updates.is_empty() {
        debug!("No updates available");
    }
    for (pkgbase, update) in &updates {
        println!("{pkgbase}: {} -> {}", update.current, update.new);
    }
    Ok(())
}

/// Drops packages that moved to the official repositories, then builds out-of-date ones.
pub fn update(repo: &mut Repo, packages: &[String], makepkg: MakepkgFlags) -> Result<()> {
    repo.clean_clones()?;
    repo.sign_database()?;
    repo.pacsync()?;
    repo.create_aur_cache()?;

    let official = Db::official()?;
    let db = repo.db()?;
    let in_official: BTreeSet<String> = db
        .packages()
        .filter(|package| {
            official
                .iter()
                .any(|other| other.name() != repo.name && other.contains(&package.name))
        })
        .map(|package| package.name.clone())
        .collect();
    let (manual, to_remove): (Vec<String>, Vec<String>) = in_official
        .into_iter()
        .partition(|name| repo.state.manual().contains(name));
    if !manual.is_empty() {
        warning!(
            "Found {} manual package(s) now in official repos (not removing):",
            manual.len()
        );
        for package in &manual {
            warning!("  - {package}");
        }
    }
    if !to_remove.is_empty() {
        info!(
            "Found {} package(s) now in official repos, removing from {}:",
            to_remove.len(),
            repo.name
        );
        for package in &to_remove {
            info!("  - {package}");
        }
        maintain::remove(repo, &to_remove)?;
    }

    let db = repo.db()?;
    let pkgbases = resolve_pkgbases(repo, &db, packages, Unknown::Skip);
    info!("Checking for package updates...");
    let updates = check_updates(repo, &db, &pkgbases)?;
    if updates.is_empty() {
        info!("No updates available");
        return Ok(());
    }
    info!("Found updates for {} package(s):", updates.len());
    for (pkgbase, update) in &updates {
        info!("  {pkgbase}: {} -> {}", update.current, update.new);
    }

    let needed = needed_after(repo, &db, &updates);
    debug!(
        "Filtering updates (needed after update: {} packages)...",
        needed.len()
    );
    let to_update: BTreeSet<String> = updates
        .keys()
        .filter(|pkgbase| needed.contains(*pkgbase))
        .cloned()
        .collect();
    if to_update.is_empty() {
        info!("No packages to update (all updates would result in orphaned packages)");
        return Ok(());
    }

    let sorted = sort_by_depth(repo, &db, &to_update, &updates);
    let (failed, skipped) = build(repo, &db, &sorted, &updates, makepkg)?;
    repo.finish_with_paccache()?;

    if !failed.is_empty() {
        error!("{} package(s) failed to build:", failed.len());
        for package in &failed {
            error!("  - {package}");
        }
    }
    if !skipped.is_empty() {
        warning!(
            "{} package(s) skipped due to failed dependencies:",
            skipped.len()
        );
        let mut skipped = skipped;
        skipped.sort();
        for package in &skipped {
            warning!("  - {package}");
        }
    }
    Ok(())
}

/// The pkgbases of repository packages that depend, in any way, on one of `targets`.
pub fn dependents(db: &Db, targets: &[String]) -> BTreeSet<String> {
    db.packages()
        .filter(|package| {
            package
                .all_depends()
                .any(|dep| targets.iter().any(|target| target == dep))
        })
        .map(|package| package.base.clone())
        .collect()
}

/// Which packages `rebuild` builds.
pub enum RebuildTargets {
    /// Every package but manual ones, including those the database can't read.
    All,
    /// These package names or pkgbases.
    Packages(Vec<String>),
    /// The pkgbases that depend on these packages.
    DependentsOf(Vec<String>),
}

/// Rebuilds packages from fresh clones, whether or not they are out of date.
pub fn rebuild(repo: &Repo, targets: &RebuildTargets, makepkg: MakepkgFlags) -> Result<()> {
    repo.sign_database()?;
    repo.pacsync()?;
    repo.create_aur_cache()?;
    let db = repo.db()?;

    let pkgbases = match targets {
        RebuildTargets::All => {
            let mut pkgbases = resolve_pkgbases(repo, &db, &[], Unknown::Skip);
            // An unreadable entry gives only its package name, which may not be its pkgbase;
            // fetching a split package's name fails and is reported.
            pkgbases.extend(
                db.unreadable()
                    .keys()
                    .filter(|name| !repo.state.manual().contains(*name))
                    .cloned(),
            );
            pkgbases
        }
        RebuildTargets::Packages(packages) => resolve_pkgbases(repo, &db, packages, Unknown::Keep),
        RebuildTargets::DependentsOf(depends_on) => {
            let pkgbases = dependents(&db, depends_on);
            if pkgbases.is_empty() {
                info!(
                    "No packages in {} depend on: {}",
                    repo.name,
                    depends_on.join(", ")
                );
                return Ok(());
            }
            info!(
                "Found {} package(s) depending on: {}",
                pkgbases.len(),
                depends_on.join(", ")
            );
            pkgbases
        }
    };
    if pkgbases.is_empty() {
        info!("No packages to rebuild");
        return Ok(());
    }
    info!("Rebuilding {} package(s):", pkgbases.len());
    for pkgbase in &pkgbases {
        info!("  - {pkgbase}");
    }
    for pkgbase in &pkgbases {
        if !repo.aur_fetch(pkgbase)? {
            error!("Failed to fetch {pkgbase}");
            continue;
        }
        if repo.aur_build(&repo.aur_cache.join(pkgbase), makepkg, true)? {
            repo.sign_database()?;
        } else {
            error!("Failed to build {pkgbase}");
        }
    }
    repo.finish_with_paccache()
}

#[cfg(test)]
mod tests {
    use alpm_srcinfo::SourceInfoV1;

    use super::{SrcDeps, is_vcs};

    const SRCINFO: &str = "pkgbase = foo
\tpkgdesc = Foo
\tpkgver = 1.2
\tpkgrel = 3
\tepoch = 1
\tarch = x86_64
\tmakedepends = cmake>=3
\tdepends = glibc
\toptdepends = bar: for bars

pkgname = foo

pkgname = foo-extra
\tdepends = foo
";

    #[test]
    fn reads_version_and_dependencies() {
        let info = SourceInfoV1::from_string(SRCINFO).unwrap();
        assert_eq!(info.base.version.to_string(), "1:1.2-3");
        let deps = SrcDeps::of(&info).unwrap();
        assert_eq!(deps.depends, ["glibc", "foo"]);
        assert_eq!(deps.optdepends, ["bar", "bar"]);
        assert_eq!(deps.makedepends, ["cmake", "cmake"]);
    }

    #[test]
    fn detects_vcs_packages() {
        assert!(is_vcs("foo-git"));
        assert!(!is_vcs("foo-bin"));
    }
}
