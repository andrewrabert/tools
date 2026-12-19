mod cli;

use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context as _, Error, Result, anyhow, bail};
use bertbox_rhai::Stopped;
use rhai::{Array, Dynamic, EvalAltResult, Scope};

use crate::source::Source;
use crate::tools::Tool;
pub use crate::tools::rhaix::cli::Rhaix;

impl Tool for Rhaix {
    const ABOUT: &'static str = "Run a Rhai script";

    fn run(self) -> ExitCode {
        match run(self) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                if let Some(stopped) = error.downcast_ref::<Stopped>() {
                    return stopped.print().unwrap_or(ExitCode::FAILURE);
                }
                anstream::eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

fn run(args: Rhaix) -> Result<()> {
    if args.docs {
        io::stdout().write_all(bertbox_rhai::docs().as_bytes())?;
        return Ok(());
    }
    let mut words = args.script.into_iter();
    let source = words.next().map_or(Source::Stdin, Source::from);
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
    let returned = script.run()?;
    let mut stdout = io::stdout().lock();
    if let Returned::Value(value) = returned {
        writeln!(stdout, "{value}")?;
    }
    stdout.flush()?;
    Ok(())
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

/// What a script ends with, in debug form.
#[derive(Debug, PartialEq, Eq)]
enum Returned {
    Unit,
    Value(String),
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
        Ok(Self {
            code,
            file,
            entry: Entry::Main(arguments),
        })
    }

    fn run(self) -> Result<Returned> {
        let engine = bertbox_rhai::engine(self.file.as_deref());
        let mut ast = engine
            .compile(&self.code)
            .map_err(|error| anyhow!("{error}"))?;
        let name = self
            .file
            .as_ref()
            .map_or_else(|| "<stdin>".to_owned(), |path| path.display().to_string());
        ast.set_source(name.as_str());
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
        let value = ended.map_err(|error| match error.unwrap_inner() {
            EvalAltResult::ErrorRuntime(value, _) if value.is::<Stopped>() => {
                Error::from(value.clone().cast::<Stopped>())
            }
            _ => anyhow!("{error}"),
        })?;
        Ok(if value.is_unit() {
            Returned::Unit
        } else {
            Returned::Value(format!("{value:?}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main(code: &str, args: &[&str]) -> Result<Returned> {
        Script {
            code: code.to_owned(),
            file: None,
            entry: Entry::Main(args.iter().map(ToString::to_string).collect()),
        }
        .run()
    }

    fn value(text: &str) -> Returned {
        Returned::Value(text.to_owned())
    }

    #[test]
    fn runs_code_from_its_top() {
        let code = |code: &str| Script {
            code: code.to_owned(),
            file: None,
            entry: Entry::Code,
        };
        assert_eq!(code("let x = 2; x * 21").run().unwrap(), value("42"));
        assert_eq!(code("let x = 2;").run().unwrap(), Returned::Unit);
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
    fn stops_on_wrong_arguments_to_the_script() {
        let code = r#"fn main(args) { cli::command("tool").try_get_matches_from(args) }"#;
        let error = main(code, &["--nope"]).unwrap_err();
        assert!(error.downcast_ref::<Stopped>().is_some(), "{error}");
    }
}
