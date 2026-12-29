use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

#[derive(Args)]
#[command(about = <Self as crate::tools::Tool>::ABOUT)]
pub struct CodexConfig {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    #[command(about = "install resources and reconcile the managed Codex setup")]
    Apply {
        #[arg(value_name = "DIR")]
        dir: PathBuf,
        #[command(flatten)]
        host: Host,
        #[arg(
            short = 'n',
            long,
            help = "print changes without writing or running Codex"
        )]
        dry_run: bool,
    },
    #[command(about = "export user configuration and resources as a flattened definition")]
    Export {
        #[arg(value_name = "DIR")]
        dir: PathBuf,
        #[arg(short, long, help = "replace existing definition files")]
        force: bool,
        #[arg(short = 'n', long, help = "print files without writing")]
        dry_run: bool,
    },
    #[command(about = "validate the selected host's complete definition without changing anything")]
    Validate {
        #[arg(value_name = "DIR")]
        dir: PathBuf,
        #[command(flatten)]
        host: Host,
    },
    #[command(about = "refresh managed marketplaces and reinstall managed plugins")]
    Update {
        #[arg(short = 'n', long, help = "print commands without running Codex")]
        dry_run: bool,
    },
    #[command(about = "describe the definition directory, file formats and reconciliation")]
    Docs,
    #[command(about = "print a resource definition template")]
    New {
        #[arg(value_enum)]
        kind: Template,
    },
}

#[derive(Args)]
pub struct Host {
    #[arg(long = "host", env = "HOST_DOTFILES", value_name = "HOST", value_parser = host_name,
        help = "select hosts/HOST.yaml; defaults to this machine's hostname")]
    name: Option<String>,
}

fn host_name(value: &str) -> Result<String, String> {
    super::spec::name(value).map_err(|error| error.to_string())?;
    Ok(value.to_owned())
}

impl Host {
    pub fn resolve(self) -> anyhow::Result<String> {
        let name = match self.name {
            Some(name) => name,
            None => nix::unistd::gethostname()?.to_string_lossy().into_owned(),
        };
        super::spec::name(&name)?;
        Ok(name)
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Template {
    Mcp,
    Provider,
    Profile,
    Marketplace,
    Plugin,
    Host,
    Agent,
}

impl Template {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Mcp => "command: example-server\nargs: [mcp]\nenabled: true\n",
            Self::Provider => {
                "name: Local\nbase_url: http://localhost:1234/v1\nwire_api: responses\n"
            }
            Self::Profile => "model_reasoning_effort: high\n",
            Self::Marketplace => {
                "source_type: git\nsource: https://example.com/team/plugins.git\nref: main\nsparse_paths: []\n"
            }
            Self::Plugin => "# Filename: plugins/example@marketplace.yaml\nenabled: true\n",
            Self::Host => {
                "settings: {}\nmcp: {}\nproviders: {}\nprofiles: {}\nmarketplaces: {}\nplugins: {}\n"
            }
            Self::Agent => {
                "name = \"reviewer\"\ndescription = \"Review changes\"\ndeveloper_instructions = \"Identify correctness issues and missing tests.\"\n"
            }
        }
    }
}
