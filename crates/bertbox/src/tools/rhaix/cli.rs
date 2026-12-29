use std::ffi::OsString;
use std::path::PathBuf;

use clap::{Args as ClapArgs, Subcommand};

use crate::completions::Shell;

#[derive(ClapArgs)]
#[command(
    about = <Self as crate::tools::Tool>::ABOUT,
    after_help = "Use 'rhaix run --help' for script execution and 'rhaix completions --help' for shell completion setup.\nThe language is described at https://rhai.rs/book/"
)]
pub struct Rhaix {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Run a Rhai script
    Run(Run),
    /// Generate shell completions from a script's `command()` declaration
    Completions(Completions),
    /// Print the reference of the modules available to scripts
    Docs,
}

#[derive(ClapArgs)]
#[command(after_help = "\
A script runs from its top, then from `fn main()`, or `fn main(args)` to take ARGS as an array of strings, if it has one.
--code is run as a script of its own, without ARGS.
Either can reach files, processes, users, the terminal and the command line through the modules 'rhaix docs' describes.
A relative `import` path is found from the directory of FILE, whichever module imports it.

What the script writes to stdout is followed by the value it ends with, in debug form, unless that is ().
A script that does not compile or throws prints why to stderr and exits 1, or 2 for wrong arguments to its `cli` command.
process::exit(CODE) exits with CODE and prints nothing; to exit with an error message,
call stderr.writeln(\"...\") first.

With --complete, or COMPLETE in the environment, nothing of that happens: the script's `fn command()` is asked
what could come next after ARGS, which are `--` and the words of the command line so far, and the answer is
printed as SHELL reads it. That is how the completions 'rhaix completions' writes ask a script; see its --help.

Examples:
  rhaix run -c '[1, 2, 3, 4].reduce(|sum, n| sum + n, 0)'
  rhaix run script.rhai first second
  echo 'stdout.writeln(\"hello\")' | rhaix run -

An executable script can start with: #!/usr/bin/env -S rhaix run")]
pub struct Run {
    /// Rhai file to run, or - for stdin [default: stdin, unless it is a terminal]
    /// and the arguments for its main, where options after FILE belong too
    // One argument, as an option right after FILE would otherwise be taken for one of this tool.
    #[arg(
        value_names = ["FILE", "ARGS"],
        num_args = 0..,
        trailing_var_arg = true,
        conflicts_with = "code"
    )]
    pub script: Vec<OsString>,
    /// Rhai code to run
    #[arg(short, long, value_name = "CODE")]
    pub code: Option<String>,
    /// Answer SHELL what could come next on the script's command line
    #[arg(
        long,
        env = Shell::ASKING,
        value_name = "SHELL",
        conflicts_with = "code"
    )]
    pub complete: Option<Shell>,
}

#[derive(ClapArgs)]
#[command(after_help = "\
FILE must define fn command() returning a cli::Command, for example:
  fn command() {
      cli::command(\"backup\")
          .arg(cli::arg(\"source\").required(true))
  }
  fn main(args) {
      let matches = command().try_get_matches_from(args);
      // Perform the work here.
  }

The completions hold nothing of the declaration: they make the shell run the executable named by
cli::command (backup above), found on PATH, with COMPLETE=SHELL in its environment each time it completes,
so that executable must run FILE with 'rhaix run', as one that starts with #!/usr/bin/env -S rhaix run does.
Each time, that runs top-level initialization, imports, and command(); it does not call main().
Keep operational work in main(), and stdout clear outside it. Imports are resolved as with 'rhaix run'.
An argument completes to what its closure returns: cli::arg(\"name\").value_candidates(|| [\"a\", \"b\"])
The completions change only when the name does, not with the rest of the declaration.

Zsh setup for an executable named backup:
  mkdir -p ~/.zsh/completions
  rhaix completions zsh backup.rhai --output ~/.zsh/completions/_backup
Add these lines to ~/.zshrc, placing fpath before your existing compinit if any:
  fpath=(~/.zsh/completions $fpath)
  autoload -Uz compinit
  compinit
Start a new shell, then type 'backup ' and press Tab.

Fish setup (run these commands in fish):
  mkdir -p $__fish_config_dir/completions
  rhaix completions fish backup.rhai --output $__fish_config_dir/completions/backup.fish
Start a new shell, then type 'backup ' and press Tab.")]
pub struct Completions {
    #[arg(value_name = "SHELL")]
    pub shell: Shell,
    /// Rhai file declaring `command()`
    #[arg(value_name = "FILE", value_hint = clap::ValueHint::FilePath)]
    pub file: PathBuf,
    /// Write completions to this file, separate from script output [default: stdout]
    #[arg(short, long, value_name = "PATH", value_hint = clap::ValueHint::FilePath)]
    pub output: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        rhaix: Rhaix,
    }

    #[test]
    fn run_passes_options_after_the_file_to_the_script() {
        let cli =
            Cli::try_parse_from(["rhaix", "run", "backup.rhai", "--help", "--code", "x"]).unwrap();
        let Command::Run(run) = cli.rhaix.command else {
            panic!("expected run");
        };
        assert_eq!(run.script, ["backup.rhai", "--help", "--code", "x"]);
        assert!(run.code.is_none());
        assert!(Cli::try_parse_from(["rhaix", "run", "-c", "1", "backup.rhai"]).is_err());
    }

    #[test]
    fn requires_explicit_subcommands() {
        for args in [
            vec!["rhaix"],
            vec!["rhaix", "backup.rhai"],
            vec!["rhaix", "--docs"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
        assert!(matches!(
            Cli::try_parse_from(["rhaix", "docs"])
                .unwrap()
                .rhaix
                .command,
            Command::Docs
        ));
        assert!(Cli::try_parse_from(["rhaix", "completions", "bash", "backup.rhai"]).is_err());
    }

    #[test]
    fn completion_options_can_follow_the_file() {
        let cli = Cli::try_parse_from([
            "rhaix",
            "completions",
            "zsh",
            "backup.rhai",
            "--output",
            "_backup",
        ])
        .unwrap();
        let Command::Completions(completions) = cli.rhaix.command else {
            panic!("expected completions");
        };
        assert_eq!(completions.file, PathBuf::from("backup.rhai"));
        assert_eq!(completions.output, Some(PathBuf::from("_backup")));
    }
}
