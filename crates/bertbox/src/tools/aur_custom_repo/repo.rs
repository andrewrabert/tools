//! The repository: its directory, database, package list, and the programs that maintain them.
use std::cell::Cell;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result, bail};
use nix::errno::Errno;
use nix::fcntl::{Flock, FlockArg};

use alpm_types::{EntryName, PackageFileName};

use crate::dirs;
use crate::tools::aur_custom_repo::alpm::Db;
use crate::tools::aur_custom_repo::cli::MakepkgFlags;
use crate::tools::aur_custom_repo::log::{debug, warning};
use crate::tools::aur_custom_repo::state::State;

const PACKAGE_SUFFIXES: [&str; 2] = [".pkg.tar.zst", ".pkg.tar.xz"];

pub struct Settings {
    pub name: String,
    /// The repository directory; canonical once the repository is open.
    pub directory: PathBuf,
    pub config: PathBuf,
    pub remote: Option<String>,
    pub sign_key: Option<String>,
}

pub struct Repo {
    pub settings: Settings,
    /// The database file repo-add maintains, with symlinks resolved.
    db_file: PathBuf,
    /// Where aurutils clones AUR packages.
    pub aur_cache: PathBuf,
    pub state: State,
    /// Whether an aurutils command failed.
    failed: Cell<bool>,
    _lock: Flock<File>,
}

impl Repo {
    /// Locks the repository directory and checks that pacman.conf serves it as `name`.
    pub fn open(mut settings: Settings) -> Result<Self> {
        settings.directory = fs::canonicalize(&settings.directory)
            .with_context(|| format!("resolving {}", settings.directory.display()))?;
        let directory = &settings.directory;
        let handle =
            File::open(directory).with_context(|| format!("opening {}", directory.display()))?;
        let lock = match Flock::lock(handle, FlockArg::LockExclusiveNonblock) {
            Ok(lock) => lock,
            Err((_, Errno::EWOULDBLOCK)) => {
                bail!("another aur-custom-repo is using {}", directory.display())
            }
            Err((_, error)) => {
                return Err(error).with_context(|| format!("locking {}", directory.display()));
            }
        };
        let db_file = configured_db_file(&settings.name)?;
        if db_file.parent() != Some(directory.as_path()) {
            bail!(
                "pacman.conf serves repository {} from {}, not {}",
                settings.name,
                db_file.parent().unwrap_or(&db_file).display(),
                directory.display()
            );
        }
        let state = State::load(&settings.config)?;
        Ok(Self {
            settings,
            db_file,
            aur_cache: dirs::cache()?.join("aurutils").join("sync"),
            state,
            failed: Cell::new(false),
            _lock: lock,
        })
    }

    pub const fn failed(&self) -> bool {
        self.failed.get()
    }

    /// The repository database as it is on disk now.
    pub fn db(&self) -> Result<Db> {
        Db::read(&self.settings.name, &self.db_file)
    }

    pub fn is_package_file(path: &Path) -> bool {
        path.file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| PACKAGE_SUFFIXES.iter().any(|suffix| name.ends_with(suffix)))
    }

    /// Package files in the repository directory, in name order.
    pub fn package_files(&self) -> Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.settings.directory)
            .with_context(|| format!("reading {}", self.settings.directory.display()))?
        {
            let path = entry?.path();
            if Self::is_package_file(&path) {
                files.push(path);
            }
        }
        files.sort();
        Ok(files)
    }

    /// A command that signs with the repository's sign key, for programs that read GPGKEY.
    fn signing_command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        if let Some(key) = &self.settings.sign_key {
            command.env("GPGKEY", key);
        }
        command
    }

    /// Writes a detached signature next to `path`.
    pub fn sign(&self, path: &Path) -> Result<()> {
        let mut command = Command::new("gpg");
        command.args(["--yes", "--detach-sign", "--use-agent", "--no-armor"]);
        if let Some(key) = &self.settings.sign_key {
            command.arg("--local-user").arg(key);
        }
        command.arg("--output").arg(signature_path(path)).arg(path);
        run(&mut command)
    }

    pub fn sign_database(&self) -> Result<()> {
        for suffix in ["db", "files"] {
            self.sign(
                &self
                    .settings
                    .directory
                    .join(format!("{}.{suffix}", self.settings.name)),
            )?;
        }
        Ok(())
    }

    /// Refreshes pacman's copy of the database.
    pub fn pacsync(&self) -> Result<()> {
        let mut command = Command::new("sudo");
        command
            .arg("pacsync")
            .arg(&self.settings.name)
            .stderr(Stdio::null());
        let output = output(&mut command)?;
        if !output.status.success() {
            bail!("{command:?} failed: {}", output.status);
        }
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            debug!("{line}");
        }
        Ok(())
    }

    /// Removes all but the newest package file of each package.
    pub fn paccache(&self) -> Result<()> {
        run(Command::new("paccache")
            .args(["--remove", "--keep", "1", "--cachedir"])
            .arg(&self.settings.directory))
    }

    /// Publishes the directory to the repository's remote.
    pub fn publish(&self) -> Result<()> {
        let Some(remote) = &self.settings.remote else {
            bail!("the repository has no remote to publish to");
        };
        let mut source = self.settings.directory.clone().into_os_string();
        source.push("/");
        run(Command::new("rsync")
            .args(["-avz", "--progress", "--delete-after"])
            .arg(source)
            .arg(remote))
    }

    /// Publishes the directory when the repository has a remote.
    pub fn publish_if_remote(&self) -> Result<()> {
        if self.settings.remote.is_none() {
            debug!("No remote; not publishing");
            return Ok(());
        }
        self.publish()
    }

    /// Signs the database, refreshes pacman's copy and publishes it.
    pub fn finish(&self) -> Result<()> {
        self.sign_database()?;
        self.pacsync()?;
        self.publish_if_remote()
    }

    /// Like `finish`, also dropping older package files.
    pub fn finish_with_paccache(&self) -> Result<()> {
        self.sign_database()?;
        self.pacsync()?;
        self.paccache()?;
        self.publish_if_remote()
    }

    pub fn repo_add(&self, path: &Path) -> Result<()> {
        run(self
            .signing_command("repo-add")
            .arg("--sign")
            .arg(&self.db_file)
            .arg(path))
    }

    /// Removes packages from the database; returns whether repo-remove succeeded.
    pub fn repo_remove<'a>(&self, packages: impl IntoIterator<Item = &'a String>) -> Result<bool> {
        status(
            self.signing_command("repo-remove")
                .arg("--sign")
                .arg(&self.db_file)
                .args(packages),
        )
    }

    /// The package files in the directory built as `entry`'s package and version.
    pub fn files_of(&self, entry: &EntryName) -> Result<Vec<PathBuf>> {
        Ok(self
            .package_files()?
            .into_iter()
            .filter(|path| {
                PackageFileName::try_from(path.as_path()).is_ok_and(|file_name| {
                    file_name.name() == entry.name() && file_name.version() == entry.version()
                })
            })
            .collect())
    }

    /// Deletes a package file and its signature from the directory.
    pub fn delete_package_file(&self, filename: &str) -> Result<()> {
        let path = self.settings.directory.join(filename);
        remove_file(&path)?;
        remove_file(&signature_path(&path))
    }

    /// Deletes the aurutils clone of a package.
    pub fn delete_clone(&self, name: &str) -> Result<()> {
        remove_tree(&self.aur_cache.join(name))
    }

    pub fn create_aur_cache(&self) -> Result<()> {
        fs::create_dir_all(&self.aur_cache)
            .with_context(|| format!("creating {}", self.aur_cache.display()))
    }

    /// Directories in the aurutils cache.
    pub fn clones(&self) -> Result<Vec<PathBuf>> {
        let entries = match fs::read_dir(&self.aur_cache) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", self.aur_cache.display()));
            }
        };
        let mut clones = Vec::new();
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                clones.push(entry.path());
            }
        }
        clones.sort();
        Ok(clones)
    }

    /// Removes untracked files (downloaded sources, src/, pkg/) from each AUR clone,
    /// as in the aur-gc example of aur(1); -ff also removes nested repositories.
    pub fn clean_clones(&self) -> Result<()> {
        for clone in self.clones()? {
            if !clone.join(".git").is_dir() {
                continue;
            }
            // Build trees can hold read-only files, such as a Go module cache.
            for build_dir in [clone.join("src"), clone.join("pkg")] {
                if build_dir.exists() {
                    make_writable(&build_dir)?;
                }
            }
            let output = output(
                Command::new("git")
                    .arg("-C")
                    .arg(&clone)
                    .args(["clean", "-xffdq"]),
            )?;
            if !output.status.success() {
                warning!(
                    "Failed to clean {}: {}",
                    clone.display(),
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
        }
        Ok(())
    }

    /// Package names the config needs: its aur packages and everything they depend on.
    pub fn needed(&self, db: &Db) -> BTreeSet<String> {
        let mut needed: BTreeSet<String> = self.state.aur().clone();
        let mut pending: Vec<String> = needed.iter().cloned().collect();
        while let Some(name) = pending.pop() {
            let Some(package) = db.get(&name) else {
                continue;
            };
            for dep in package.all_depends() {
                if needed.insert(dep.to_owned()) {
                    pending.push(dep.to_owned());
                }
            }
        }
        needed
    }

    /// Repository packages that nothing needs, by name, pkgbase or provides, and that aren't manual.
    pub fn orphans(&self, db: &Db) -> BTreeSet<String> {
        let needed = self.needed(db);
        let manual = self.state.manual();
        db.packages()
            .filter(|package| {
                let is_needed = [&package.name, &package.base]
                    .into_iter()
                    .chain(&package.provides)
                    .any(|identifier| needed.contains(identifier));
                let is_manual = manual.contains(&package.name) || manual.contains(&package.base);
                !is_needed && !is_manual
            })
            .map(|package| package.name.clone())
            .collect()
    }

    /// Fetches a package's AUR clone into the cache; returns whether it succeeded.
    pub fn aur_fetch(&self, pkgbase: &str) -> Result<bool> {
        let mut command = Command::new("aur");
        command
            .args(["fetch", "--reset", "--", pkgbase])
            .current_dir(&self.aur_cache);
        let success = output(&mut command)?.status.success();
        Ok(self.record(success))
    }

    /// Builds AUR packages and their dependencies into the repository; returns whether it succeeded.
    pub fn aur_sync(
        &self,
        packages: &[&str],
        makepkg: MakepkgFlags,
        cwd: Option<&Path>,
    ) -> Result<bool> {
        let mut command = self.signing_command("aur");
        command
            .args(["sync", "--no-view", "--no-confirm", "--sign", "--no-ver"])
            .arg(format!("--database={}", self.settings.name));
        if let Some(margs) = makepkg.margs() {
            command.arg("--margs").arg(margs);
        }
        command.arg("--").args(packages);
        if let Some(cwd) = cwd {
            command.current_dir(cwd);
        }
        let success = status(&mut command)?;
        Ok(self.record(success))
    }

    /// Builds the package in a clone into the repository; returns whether it succeeded.
    pub fn aur_build(
        &self,
        clone: &Path,
        makepkg: MakepkgFlags,
        clean_build: bool,
    ) -> Result<bool> {
        let mut command = self.signing_command("aur");
        command
            .arg("build")
            .arg(format!("--database={}", self.settings.name))
            .args(["--sign", "--syncdeps", "--force"]);
        if clean_build {
            command.arg("--cleanbuild");
        }
        if let Some(margs) = makepkg.margs() {
            command.arg("--margs").arg(margs);
        }
        command.current_dir(clone);
        let success = status(&mut command)?;
        Ok(self.record(success))
    }

    fn record(&self, success: bool) -> bool {
        if !success {
            self.failed.set(true);
        }
        success
    }
}

/// The database file pacman.conf configures for repository `name`, as aurutils resolves it.
fn configured_db_file(name: &str) -> Result<PathBuf> {
    let mut command = Command::new("aur");
    command.args(["repo", "--database", name, "--path"]);
    let output = output(&mut command)?;
    if !output.status.success() {
        bail!(
            "{command:?} failed: {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let path = String::from_utf8(output.stdout).context("reading the output of aur repo")?;
    let path = PathBuf::from(path.trim_end_matches('\n'));
    fs::canonicalize(&path).with_context(|| format!("resolving {}", path.display()))
}

pub fn signature_path(path: &Path) -> PathBuf {
    let mut signature = path.as_os_str().to_owned();
    signature.push(".sig");
    PathBuf::from(signature)
}

fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Removes a directory tree, making it writable first if it has to.
pub fn remove_tree(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            warning!(
                "Permission denied removing {}, fixing permissions and retrying",
                path.display()
            );
            make_writable(path)?;
            fs::remove_dir_all(path).with_context(|| format!("removing {}", path.display()))
        }
        Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
    }
}

fn make_writable(path: &Path) -> Result<()> {
    run(Command::new("chmod").args(["-R", "u+rwX", "--"]).arg(path))
}

/// Runs a command with inherited output and fails unless it succeeds.
pub fn run(command: &mut Command) -> Result<()> {
    if !status(command)? {
        bail!("{command:?} failed");
    }
    Ok(())
}

/// Runs a command with inherited output; returns whether it succeeded.
pub fn status(command: &mut Command) -> Result<bool> {
    debug!("Running {command:?}");
    let status = command
        .status()
        .with_context(|| format!("running {command:?}"))?;
    Ok(status.success())
}

/// Runs a command, capturing its output.
pub fn output(command: &mut Command) -> Result<Output> {
    debug!("Running {command:?}");
    command
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("running {command:?}"))
}
