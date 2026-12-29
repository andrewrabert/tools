mod cli;
mod completions;

use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context as _, Result, anyhow, bail};
use bertbox_rhai::{Exit, Purpose, Stopped};
use rhai::{AST, Array, Dynamic, Engine, EvalAltResult, Scope};

use crate::highlight::{Color, Text};
use crate::source::Source;
use crate::tools::Tool;
pub use crate::tools::rhaix::cli::Rhaix;

impl Tool for Rhaix {
    const ABOUT: &'static str = "Run a Rhai script";

    fn run(self) -> Result<ExitCode> {
        let result = match self.command {
            cli::Command::Run(args) => run(args),
            cli::Command::Completions(args) => completions::run(args).map(|()| ExitCode::SUCCESS),
            // Colored always: anstream strips the colors a stdout that should not show them.
            cli::Command::Docs => Text::Markdown(bertbox_rhai::DOCS)
                .highlight(&Color::Always)
                .map_err(|failure| failure.error)
                .and_then(|docs| Ok(anstream::stdout().write_all(docs.as_bytes())?))
                .map(|()| ExitCode::SUCCESS),
        };
        match result {
            Ok(code) => Ok(code),
            Err(error) => {
                if let Some(stopped) = error.downcast_ref::<Stopped>() {
                    return Ok(stopped.print().unwrap_or(ExitCode::FAILURE));
                }
                anstream::eprintln!("Error: {error:?}");
                Ok(ExitCode::FAILURE)
            }
        }
    }
}

fn run(args: cli::Run) -> Result<ExitCode> {
    let mut words = args.script.into_iter();
    let source = words.next().map_or(Source::Stdin, Source::from);
    if let Some(shell) = args.complete {
        let script = Script::read(&source, Vec::new())?;
        return completions::complete(shell, &script, words.collect()).map(|()| ExitCode::SUCCESS);
    }
    let script = match (args.code, source) {
        (Some(code), _) => Script {
            code,
            file: None,
            entry: Entry::Code,
        },
        (None, Source::Stdin) if io::stdin().is_terminal() => {
            bail!("a FILE or --code is required when stdin is a terminal");
        }
        (None, source) => {
            let arguments = words
                .map(|word| {
                    word.into_string()
                        .map_err(|word| anyhow!("argument {} is not UTF-8", word.display()))
                })
                .collect::<Result<_>>()?;
            Script::read(&source, arguments)?
        }
    };
    match script.run()? {
        Ended::Unit => Ok(ExitCode::SUCCESS),
        Ended::Value(value) => {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "{value}")?;
            stdout.flush()?;
            Ok(ExitCode::SUCCESS)
        }
        Ended::Exit(Exit(code)) => Ok(ExitCode::from(code)),
    }
}

/// Rhai code and where it starts.
struct Script {
    code: String,
    /// Where the code was read from, which its imports are found from.
    file: Option<PathBuf>,
    entry: Entry,
}

/// Where a script starts.
enum Entry {
    /// Code given on the command line, which runs from its top.
    Code,
    /// A script's top, then its `main` if it has one, given these arguments.
    Main(Vec<String>),
}

/// Outcome of running a script without an error.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    Unit,
    /// Return value formatted in debug form.
    Value(String),
    /// Explicit exit via `process::exit`.
    Exit(Exit),
}

impl Script {
    fn read(source: &Source, arguments: Vec<String>) -> Result<Self> {
        let mut code = String::new();
        let file = match source {
            Source::Stdin => None,
            Source::File(path) => Some(path.clone()),
        };
        source.open()?.read_to_string(&mut code).with_context(|| {
            format!(
                "reading {}",
                file.as_ref()
                    .map_or_else(|| "<stdin>".to_owned(), |path| path.display().to_string())
            )
        })?;
        if code.starts_with("#!") {
            let end = code.find('\n').unwrap_or(code.len());
            code.replace_range(..end, "");
        }
        Ok(Self {
            code,
            file,
            entry: Entry::Main(arguments),
        })
    }

    fn compile(&self, purpose: Purpose) -> Result<(Engine, AST)> {
        let engine = bertbox_rhai::engine(self.file.as_deref(), purpose);
        let mut ast = engine
            .compile(&self.code)
            .map_err(|error| anyhow!("{error}"))?;
        let name = self
            .file
            .as_ref()
            .map_or_else(|| "<stdin>".to_owned(), |path| path.display().to_string());
        ast.set_source(name.as_str());
        Ok((engine, ast))
    }

    fn command(&self, purpose: Purpose) -> Result<clap::Command> {
        let (engine, ast) = self.compile(purpose)?;
        let name = ast.source().unwrap_or("<stdin>");
        if !ast
            .iter_functions()
            .any(|function| function.name == "command" && function.params.is_empty())
        {
            bail!("{name}: completions require fn command() with no parameters");
        }
        let value = engine
            .call_fn::<Dynamic>(&mut Scope::new(), &ast, "command", ())
            .map_err(|error| anyhow!("{name}: calling command(): {error}"))?;
        let command = value
            .try_cast::<bertbox_rhai::Command>()
            .with_context(|| format!("{name}: command() must return a cli::Command"))?;
        command
            .into_clap()
            .with_context(|| format!("{name}: invalid command() declaration"))
    }

    fn run(self) -> Result<Ended> {
        let (engine, ast) = self.compile(Purpose::Running)?;
        let name = ast.source().unwrap_or("<stdin>");
        let main = ast
            .iter_functions()
            .find(|function| function.name == "main")
            .map(|function| function.params.len());
        let ended = match (self.entry, main) {
            (Entry::Code, _) => engine.eval_ast::<Dynamic>(&ast),
            (Entry::Main(arguments), None) if arguments.is_empty() => {
                engine.eval_ast::<Dynamic>(&ast)
            }
            (Entry::Main(_), None) => bail!("{name} has no main to take ARGS"),
            (Entry::Main(arguments), Some(1)) => engine.call_fn::<Dynamic>(
                &mut Scope::new(),
                &ast,
                "main",
                (arguments.into_iter().map(Dynamic::from).collect::<Array>(),),
            ),
            (Entry::Main(arguments), Some(0)) if arguments.is_empty() => {
                engine.call_fn::<Dynamic>(&mut Scope::new(), &ast, "main", ())
            }
            (Entry::Main(_), Some(0)) => bail!("{name}: main takes no ARGS"),
            (Entry::Main(_), Some(_)) => bail!("{name}: main takes either nothing or ARGS"),
        };
        match ended {
            Ok(value) if value.is_unit() => Ok(Ended::Unit),
            Ok(value) => Ok(Ended::Value(format!("{value:?}"))),
            Err(error) => match error.unwrap_inner() {
                EvalAltResult::ErrorTerminated(exit, _) if exit.is::<Exit>() => {
                    Ok(Ended::Exit(exit.clone().cast()))
                }
                EvalAltResult::ErrorRuntime(value, _) if value.is::<Stopped>() => {
                    Err(value.clone().cast::<Stopped>().into())
                }
                _ => Err(anyhow!("{error}")),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main(code: &str, args: &[&str]) -> Result<Ended> {
        Script {
            code: code.to_owned(),
            file: None,
            entry: Entry::Main(args.iter().map(ToString::to_string).collect()),
        }
        .run()
    }

    fn value(text: &str) -> Ended {
        Ended::Value(text.to_owned())
    }

    #[test]
    fn runs_code_from_its_top() {
        let code = |code: &str| Script {
            code: code.to_owned(),
            file: None,
            entry: Entry::Code,
        };
        assert_eq!(code("let x = 2; x * 21").run().unwrap(), value("42"));
        assert_eq!(code("let x = 2;").run().unwrap(), Ended::Unit);
        assert_eq!(code("fn main() { 1 } 2").run().unwrap(), value("2"));
    }

    #[test]
    fn gives_main_its_arguments() {
        let takes_args = "fn main(args) { args }";
        assert_eq!(
            main(takes_args, &["a", "-b"]).unwrap(),
            value(r#"["a", "-b"]"#)
        );
        assert_eq!(main(takes_args, &[]).unwrap(), value("[]"));
        assert_eq!(main("fn main() { 1 }", &[]).unwrap(), value("1"));
        assert!(main("fn main() { 1 }", &["a"]).is_err());
        assert!(main("1", &["a"]).is_err());
        assert!(main("fn main(a, b) { 1 }", &[]).is_err());
    }

    #[test]
    fn fails_when_the_script_does() {
        let error = main(r#"fn main() { throw "broken" }"#, &[]).unwrap_err();
        assert!(error.to_string().contains("broken"), "{error}");
        assert!(main("fn main() {", &[]).is_err());
    }

    #[test]
    fn exits_with_the_code_the_script_gives() {
        let exit = |code| Ended::Exit(Exit(code));
        assert_eq!(main("process::exit(3)", &[]).unwrap(), exit(3));
        assert_eq!(
            main("process::exit(0); fn main() { process::exit(4) }", &[]).unwrap(),
            exit(0)
        );
        assert_eq!(
            main(
                "fn stop() { process::exit(5) } fn main() { try { stop() } catch { 1 } }",
                &[]
            )
            .unwrap(),
            exit(5)
        );
        assert_eq!(main("exit(6)", &[]).unwrap(), value("6"));
    }

    #[test]
    fn stops_on_wrong_arguments_to_the_script() {
        let code = r#"fn main(args) { cli::command("tool").try_get_matches_from(args) }"#;
        let error = main(code, &["--nope"]).unwrap_err();
        assert!(error.downcast_ref::<Stopped>().is_some(), "{error}");
    }

    #[test]
    fn reads_executable_scripts_without_shifting_error_lines() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("script.rhai");
        std::fs::write(&file, "#!/usr/bin/env -S rhaix run\nthrow \"broken\";\n").unwrap();
        let script = Script::read(&Source::File(file), Vec::new()).unwrap();
        let error = script.run().unwrap_err();
        assert!(error.to_string().contains("line 2"), "{error}");
    }
}
