use std::io::{self, Write};
use std::iter;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Args as ClapArgs;

use crate::completions::Shell;
use crate::tools::Tool;
use crate::{APP_NAME, Cli};

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct Completions {
    #[arg(value_name = "SHELL")]
    shell: Shell,

    /// Also complete every standalone tool name
    #[arg(short, long)]
    all: bool,
}

impl Tool for Completions {
    const ABOUT: &'static str = "Generate shell completions";

    fn run(self) -> ExitCode {
        let mut stdout = io::stdout().lock();
        let result = generate(self.shell, self.all, &mut stdout)
            .and_then(|()| stdout.flush().context("writing the completions"));
        match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

pub fn generate(shell: Shell, all: bool, out: &mut dyn Write) -> Result<()> {
    match shell {
        Shell::Fish => fish(all, out),
        Shell::Zsh => zsh(all, out),
    }
}

fn fish(all: bool, out: &mut dyn Write) -> Result<()> {
    // Every name the binary answers to is a subcommand of the multicall root,
    // so building it has clap name and propagate into each of them.
    let mut cli = Cli::command_with_flags();
    cli.build();

    for command in cli.get_subcommands() {
        let name = command.get_name();
        if name != APP_NAME && !all {
            continue;
        }
        Shell::Fish.try_generate(command, out)?;
        for alias in command.get_all_aliases() {
            writeln!(out, "complete -c {alias} -w {name}")?;
        }
    }
    Ok(())
}

fn zsh(all: bool, out: &mut dyn Write) -> Result<()> {
    // Every name the binary answers to is a subcommand of the multicall root,
    // so building it has clap name and propagate into each of them.
    let mut cli = Cli::command_with_flags();
    cli.build();

    let mut functions = String::new();
    let mut services = Vec::new();
    for command in cli.get_subcommands() {
        let name = command.get_name();
        if name != APP_NAME && !all {
            continue;
        }
        let mut script = Vec::new();
        Shell::Zsh.try_generate(command, &mut script)?;
        functions.push_str(strip_loader(&String::from_utf8(script)?, name)?);
        let names: Vec<&str> = iter::once(name).chain(command.get_all_aliases()).collect();
        services.push((name, names.join(" ")));
    }

    let all_names: Vec<&str> = services.iter().map(|(_, names)| names.as_str()).collect();
    writeln!(out, "#compdef {}", all_names.join(" "))?;
    out.write_all(functions.as_bytes())?;
    for (name, names) in &services {
        writeln!(out, "compdef _{name} {names}")?;
    }
    writeln!(out, "if [ \"$funcstack[1]\" = \"_{APP_NAME}\" ]; then")?;
    writeln!(out, "    case $service in")?;
    for (name, names) in &services {
        writeln!(
            out,
            "        ({}) _{name} \"$@\" ;;",
            names.replace(' ', "|")
        )?;
    }
    writeln!(out, "    esac")?;
    writeln!(out, "fi")?;
    Ok(())
}

fn strip_loader<'a>(script: &'a str, name: &str) -> Result<&'a str> {
    let header = format!("#compdef {name}\n");
    let loader = format!(
        "if [ \"$funcstack[1]\" = \"_{name}\" ]; then\n    _{name} \"$@\"\nelse\n    compdef _{name} {name}\nfi\n"
    );
    script
        .strip_prefix(&header)
        .and_then(|script| script.strip_suffix(&loader))
        .with_context(|| format!("unexpected zsh completion layout for {name}"))
}
