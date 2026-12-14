use std::path::PathBuf;

use clap::{ArgGroup, Args, Subcommand};

use crate::tools::aur_custom_repo::repo::Settings;

#[derive(Args)]
#[command(about = "Maintain a custom pacman repository of AUR packages built with aurutils")]
pub struct AurCustomRepo {
    /// Print debug output; check and update also report ignored versions
    #[arg(short, long, global = true)]
    pub verbose: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args)]
pub struct RepoArgs {
    /// TOML file listing the repository's packages; add, remove and ignore rewrite it
    #[arg(long, value_name = "PATH")]
    pub config: PathBuf,
    /// Repository name, as its section in pacman.conf
    #[arg(long)]
    pub name: String,
    /// Repository directory; must be the file:// Server of the repository in pacman.conf
    #[arg(long, value_name = "DIR")]
    pub directory: PathBuf,
    /// rsync destination the repository directory is published to
    #[arg(long, value_name = "DEST")]
    pub remote: Option<String>,
    /// `GnuPG` key that signs packages and the database, instead of the default key
    #[arg(long, value_name = "KEY")]
    pub sign_key: Option<String>,
}

impl From<RepoArgs> for Settings {
    fn from(args: RepoArgs) -> Self {
        Self {
            name: args.name,
            directory: args.directory,
            config: args.config,
            remote: args.remote,
            sign_key: args.sign_key,
        }
    }
}

#[derive(Subcommand)]
pub enum Command {
    /// Describe the config file and its format
    Docs,
    /// Build AUR packages, or add package files, into the repository
    Add {
        #[command(flatten)]
        repository: RepoArgs,
        #[command(flatten)]
        add: AddArgs,
    },
    /// List packages in the repository
    List {
        #[command(flatten)]
        repository: RepoArgs,
        #[command(flatten)]
        list: ListArgs,
    },
    /// Remove packages the config no longer needs and clean the aurutils cache
    Prune {
        #[command(flatten)]
        repository: RepoArgs,
        /// Show what would be removed without removing it
        #[arg(long)]
        dry_run: bool,
    },
    /// Print the dependencies of repository packages as JSON
    ShowDeps {
        #[command(flatten)]
        repository: RepoArgs,
        /// Packages to show; all when omitted
        #[arg(value_name = "PACKAGE")]
        packages: Vec<String>,
    },
    /// Check that every dependency of every repository package is satisfied
    CheckDeps {
        #[command(flatten)]
        repository: RepoArgs,
    },
    /// Remove packages from the repository and the config
    Remove {
        #[command(flatten)]
        repository: RepoArgs,
        #[arg(value_name = "PACKAGE", required = true)]
        packages: Vec<String>,
    },
    /// Sign unsigned package files and the database
    Sign {
        #[command(flatten)]
        repository: RepoArgs,
        /// Re-sign package files that already have a signature
        #[arg(long)]
        all: bool,
    },
    /// Publish the repository directory to --remote
    Sync {
        #[command(flatten)]
        repository: RepoArgs,
    },
    /// List out-of-date packages without building them
    Check {
        #[command(flatten)]
        repository: RepoArgs,
        /// Packages or pkgbases to check; all but manual ones when omitted
        #[arg(value_name = "PACKAGE")]
        packages: Vec<String>,
    },
    /// Build out-of-date packages
    Update {
        #[command(flatten)]
        repository: RepoArgs,
        /// Packages or pkgbases to update; all but manual ones when omitted
        #[arg(value_name = "PACKAGE")]
        packages: Vec<String>,
        #[command(flatten)]
        makepkg: MakepkgFlags,
    },
    /// Manage repository versions that check and update skip
    Ignore {
        #[command(subcommand)]
        action: IgnoreCommand,
    },
    /// Rebuild packages even when they are up to date
    #[command(group(ArgGroup::new("targets").required(true).args(["packages", "depends_on", "all"])))]
    Rebuild {
        #[command(flatten)]
        repository: RepoArgs,
        /// Packages or pkgbases to rebuild
        #[arg(value_name = "PACKAGE")]
        packages: Vec<String>,
        /// Rebuild every package but manual ones, including those the database can't read
        #[arg(long)]
        all: bool,
        /// Rebuild the packages that depend on PKG
        #[arg(long = "dependson", value_name = "PKG")]
        depends_on: Vec<String>,
        #[command(flatten)]
        makepkg: MakepkgFlags,
    },
}

#[derive(Args)]
pub struct AddArgs {
    /// Delete package files after adding them
    #[arg(long)]
    pub rm: bool,
    /// List as manual: never updated or pruned (the default for new package files)
    #[arg(long, conflicts_with = "nomanual")]
    pub manual: bool,
    /// Keep out of the manual packages
    #[arg(long)]
    pub nomanual: bool,
    #[command(flatten)]
    pub makepkg: MakepkgFlags,
    /// AUR package names or package file paths
    #[arg(value_name = "PACKAGE", required = true)]
    pub packages: Vec<String>,
    #[command(flatten)]
    pub reason: InstallReason,
}

#[derive(Args)]
pub struct ListArgs {
    /// List only packages that nothing in the config needs
    #[arg(short, long, conflicts_with_all = ["json", "depends_on"])]
    pub orphans: bool,
    /// Print the config's packages with their in-repository dependencies as JSON
    #[arg(long, conflicts_with = "depends_on")]
    pub json: bool,
    /// With --json, include every repository package, not only the config's
    #[arg(short, long, requires = "json")]
    pub all: bool,
    /// List the pkgbases that depend on PKG
    #[arg(long = "dependson", value_name = "PKG")]
    pub depends_on: Vec<String>,
}

#[derive(Subcommand)]
pub enum IgnoreCommand {
    /// Ignore a repository version of a package
    Add {
        #[command(flatten)]
        repository: RepoArgs,
        package: String,
        /// Repository version to ignore
        #[arg(id = "ignored_version", value_name = "VERSION")]
        version: String,
        /// Why this version is ignored
        #[arg(long)]
        reason: String,
    },
    /// Stop ignoring a version, or every version when VERSION is omitted
    Remove {
        #[command(flatten)]
        repository: RepoArgs,
        package: String,
        #[arg(id = "ignored_version", value_name = "VERSION")]
        version: Option<String>,
    },
    /// List ignored versions
    List {
        #[command(flatten)]
        repository: RepoArgs,
        package: Option<String>,
    },
}

#[derive(Args, Clone, Copy)]
pub struct MakepkgFlags {
    /// Skip PGP signature checks
    #[arg(long)]
    pub skippgpcheck: bool,
    /// Skip integrity checks
    #[arg(long)]
    pub skipinteg: bool,
    /// Skip checksum checks
    #[arg(long)]
    pub skipchecksums: bool,
}

impl MakepkgFlags {
    /// The flags as the comma-separated value of aurutils' --margs, if any are set.
    pub fn margs(self) -> Option<String> {
        let flags: Vec<&str> = [
            (self.skippgpcheck, "--skippgpcheck"),
            (self.skipinteg, "--skipinteg"),
            (self.skipchecksums, "--skipchecksums"),
        ]
        .into_iter()
        .filter_map(|(set, flag)| set.then_some(flag))
        .collect();
        (!flags.is_empty()).then(|| flags.join(","))
    }
}

#[derive(clap::Args, Debug)]
pub struct InstallReason {
    /// Add as a dependency: kept out of the config's aur packages
    #[arg(long, alias = "noaur", conflicts_with = "asexplicit")]
    pub asdeps: bool,
    /// Add as explicit: listed in the config's aur packages (the default for new AUR packages)
    #[arg(long)]
    pub asexplicit: bool,
}
