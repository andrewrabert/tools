mod cli;

use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context as _, Error, Result, anyhow, bail};
use bertbox_rune::{Printing, Scripts, Stopped};
use rune::runtime::{Value, VmError, VmExecution};
use rune::{Hash, Options, Vm};

use crate::source::Source;
use crate::tools::Tool;
pub use crate::tools::runex::cli::Runex;

impl Tool for Runex {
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

fn run(args: Runex) -> Result<()> {
    if args.docs {
        io::stdout().write_all(bertbox_rune::DOCS.as_bytes())?;
        return Ok(());
    }
    let mut words = args.script.into_iter();
    let source = words.next().map_or(Source::Stdin, Source::from);
    let script = match (args.code, source) {
        (Some(code), _) => Script::body(&code)?,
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

/// Rune code and where it starts.
struct Script {
    source: rune::Source,
    entry: Entry,
}

/// Where a script starts.
enum Entry {
    /// The code is itself a function's body.
    Body,
    /// The code's `main`, given these arguments.
    Main(Vec<String>),
}

/// What a script gives back, in debug form.
#[derive(Debug, PartialEq, Eq)]
enum Returned {
    Unit,
    Value(String),
}

impl Script {
    fn body(code: &str) -> Result<Self> {
        Ok(Self {
            source: rune::Source::new("<string>", code)?,
            entry: Entry::Body,
        })
    }

    fn read(source: &Source, args: Vec<String>) -> Result<Self> {
        let name = match source {
            Source::Stdin => "<stdin>".to_owned(),
            Source::File(path) => path.display().to_string(),
        };
        let mut code = String::new();
        source
            .open()?
            .read_to_string(&mut code)
            .with_context(|| format!("reading {name}"))?;
        Ok(Self {
            source: match source {
                Source::Stdin => rune::Source::new(name, code)?,
                // The path is where the script's own `mod` files are looked up.
                Source::File(path) => rune::Source::with_path(name, code, path)?,
            },
            entry: Entry::Main(args),
        })
    }

    fn run(self) -> Result<Returned> {
        let scripts = Scripts::default();
        let context = bertbox_rune::context(&scripts, Printing::Stdout)?;
        let mut options = Options::default();
        options.script(matches!(self.entry, Entry::Body));
        let unit = scripts.compile(&context, self.source, &options)?;
        let mut vm = Vm::new(Arc::new(context.runtime()?), Arc::new(unit));
        // The fs, http, process, signal and time modules need a Tokio runtime.
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let value = self
            .entry
            .call(&mut vm)
            .and_then(|mut call| tokio.block_on(call.async_complete()).into_result())
            .map_err(|error| match scripts.report(&error) {
                Ok(report) => anyhow!("{error}\n{report}"),
                Err(emit) => Error::from(emit).context(error.to_string()),
            })?;
        vm.with(|| {
            if value.into_unit().is_ok() {
                return Ok(Returned::Unit);
            }
            match rune::from_value::<Result<Value, Value>>(value.clone()) {
                Ok(Err(error)) => Err(rune::from_value::<Stopped>(error.clone()).map_or_else(
                    |_| anyhow!("the script returned Err({error:?})"),
                    Error::from,
                )),
                Ok(Ok(value)) if value.into_unit().is_ok() => Ok(Returned::Unit),
                Ok(Ok(_)) | Err(_) => Ok(Returned::Value(format!("{value:?}"))),
            }
        })
    }
}

impl Entry {
    /// A call of the script at its start, not yet run.
    fn call(self, vm: &mut Vm) -> Result<VmExecution<&mut Vm>, VmError> {
        match self {
            Self::Body => vm.execute(Hash::EMPTY, ()),
            // A `main` without parameters is only a mistake when there are arguments for it.
            Self::Main(args)
                if args.is_empty() && vm.execute(["main"], (Vec::<String>::new(),)).is_err() =>
            {
                vm.execute(["main"], ())
            }
            Self::Main(args) => vm.execute(["main"], (args,)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main(code: &str, args: &[&str]) -> Result<Returned> {
        Script {
            source: rune::Source::new("<test>", code)?,
            entry: Entry::Main(args.iter().map(ToString::to_string).collect()),
        }
        .run()
    }

    fn value(text: &str) -> Returned {
        Returned::Value(text.to_owned())
    }

    #[test]
    fn runs_code_as_a_body() {
        let returned = Script::body("let x = 2; x * 21").unwrap().run().unwrap();
        assert_eq!(returned, value("42"));
        let returned = Script::body("let x = 2;").unwrap().run().unwrap();
        assert_eq!(returned, Returned::Unit);
    }

    #[test]
    fn gives_main_its_arguments() {
        let takes_args = "pub fn main(args) { args }";
        assert_eq!(
            main(takes_args, &["a", "-b"]).unwrap(),
            value(r#"["a", "-b"]"#)
        );
        assert_eq!(main(takes_args, &[]).unwrap(), value("[]"));
        assert_eq!(main("pub fn main() { 1 }", &[]).unwrap(), value("1"));
        assert!(main("pub fn main() { 1 }", &["a"]).is_err());
    }

    #[test]
    fn awaits_an_async_main() {
        let code = "pub async fn main() { time::sleep(time::Duration::from_millis(1)).await; 7 }";
        assert_eq!(main(code, &[]).unwrap(), value("7"));
    }

    #[test]
    fn shows_the_lines_of_every_script_a_panic_passed_through() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("loaded.rn");
        std::fs::write(
            &path,
            "// A line.\npub async fn main() { panic!(\"broken\") }",
        )
        .unwrap();
        let code = format!(
            "pub async fn main() {{\n\n  let main = script::load({path:?})?.function(\"main\")?;\n  main().await;\n}}"
        );
        let error = format!("{:?}", main(&code, &[]).unwrap_err());
        assert!(error.contains("loaded.rn:2:"), "{error}");
        assert!(error.contains("<test>:4:"), "{error}");
    }

    #[test]
    fn fails_when_the_script_does() {
        for (code, reason) in [
            ("pub fn main() { nope }", "nope"),
            ("pub fn main() { panic!(\"broken\") }", "broken"),
            ("pub fn main() { Err(\"refused\") }", "refused"),
            ("pub fn other() {}", "main"),
        ] {
            let error = format!("{:?}", main(code, &[]).unwrap_err());
            assert!(error.contains(reason), "{error}");
        }
        assert_eq!(
            main("pub fn main() { Ok(()) }", &[]).unwrap(),
            Returned::Unit
        );
    }
}
