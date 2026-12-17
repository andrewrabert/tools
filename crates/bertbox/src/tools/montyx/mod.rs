mod cli;

use std::env;
use std::ffi::OsString;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context as _, Result, anyhow, bail};
use bertbox_monty::{Script, Stopped};
use monty_types::MontyObject;

use crate::dispatch;
use crate::source::Source;
use crate::tools::Tool;
pub use crate::tools::montyx::cli::Montyx;

impl Tool for Montyx {
    fn run(self) -> ExitCode {
        match run(self) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => match error.downcast_ref::<Stopped>() {
                Some(Stopped::Exit(code)) => ExitCode::from(*code),
                Some(stopped @ (Stopped::Message(_) | Stopped::Exception(_))) => {
                    eprintln!("{stopped}");
                    ExitCode::FAILURE
                }
                Some(Stopped::Start(_)) | None => {
                    eprintln!("Error: {error:?}");
                    ExitCode::FAILURE
                }
            },
        }
    }
}

fn run(args: Montyx) -> Result<()> {
    if args.docs {
        io::stdout().write_all(bertbox_monty::DOCS.as_bytes())?;
        return Ok(());
    }
    let mut words = args.script.into_iter();
    let source = words.next().map_or(Source::Stdin, Source::from);
    let script = match (args.code, source) {
        (Some(code), _) => Script {
            name: "<string>".to_owned(),
            code,
            directory: env::current_dir()?,
            arguments: Vec::new(),
            rerun: None,
        },
        (None, Source::Stdin) if io::stdin().is_terminal() => {
            bail!("a FILE or --code is required when stdin is a terminal");
        }
        (None, source) => read(&source, words)?,
    };
    let value = script.run()?;
    let mut stdout = io::stdout().lock();
    if value != MontyObject::none() {
        writeln!(stdout, "{value}")?;
    }
    stdout.flush()?;
    Ok(())
}

fn read(source: &Source, arguments: impl Iterator<Item = OsString>) -> Result<Script> {
    let (name, directory, rerun) = match source {
        Source::Stdin => ("<stdin>".to_owned(), env::current_dir()?, None),
        Source::File(path) => {
            let name = path.display().to_string();
            // Through a symlink, the modules are next to the script itself.
            let script = path
                .canonicalize()
                .with_context(|| format!("reading {name}"))?;
            let directory = script.parent().map_or_else(PathBuf::new, PathBuf::from);
            let rerun = [
                OsString::from(format!("{}={}", dispatch::ENV_NAME, dispatch::ENV_VALUE)),
                dispatch::program()?.into(),
                "montyx".into(),
                script.into(),
            ]
            .map(utf8)
            .into_iter()
            .collect::<Result<_>>()?;
            (name, directory, Some(rerun))
        }
    };
    let mut code = String::new();
    source
        .open()?
        .read_to_string(&mut code)
        .with_context(|| format!("reading {name}"))?;
    let arguments = arguments.map(utf8).collect::<Result<_>>()?;
    Ok(Script {
        name,
        code,
        directory,
        arguments,
        rerun,
    })
}

/// A word of a command as Python has it.
fn utf8(word: OsString) -> Result<String> {
    word.into_string()
        .map_err(|word| anyhow!("{} is not UTF-8", word.display()))
}
