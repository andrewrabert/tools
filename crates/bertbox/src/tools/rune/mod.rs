mod cli;

use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context as _, Error, Result, anyhow, bail};
use rune::runtime::{Value, VmError, VmExecution};
use rune::termcolor::Buffer;
use rune::{Diagnostics, Hash, Options, Sources, Unit, Vm};

use crate::source::Source;
use crate::tools::Tool;
pub use crate::tools::rune::cli::Rune;

impl Tool for Rune {
    fn run(self) -> ExitCode {
        match run(self) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                anstream::eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

fn run(args: Rune) -> Result<()> {
    let script = match (args.code, args.script) {
        (Some(code), _) => Script::body(&code)?,
        (None, Some(Source::File(path))) => Script::read(&Source::File(path), args.args)?,
        (None, Some(Source::Stdin) | None) => {
            if io::stdin().is_terminal() {
                bail!("a FILE or --code is required when stdin is a terminal");
            }
            Script::read(&Source::Stdin, args.args)?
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
        let context = rune_modules::default_context()?;
        let mut sources = Sources::new();
        sources.insert(self.source)?;
        let unit = compile(&context, &mut sources, &self.entry)?;
        let mut vm = Vm::new(Arc::new(context.runtime()?), Arc::new(unit));
        // The fs, http, process, signal and time modules need a Tokio runtime.
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let value = self
            .entry
            .call(&mut vm)
            .and_then(|mut call| tokio.block_on(call.async_complete()).into_result())
            .map_err(|error| runtime_error(&error, &sources))?;
        vm.with(|| {
            if value.into_unit().is_ok() {
                return Ok(Returned::Unit);
            }
            match rune::from_value::<Result<Value, Value>>(value.clone()) {
                Ok(Err(error)) => Err(anyhow!("the script returned Err({error:?})")),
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

fn compile(context: &rune::Context, sources: &mut Sources, entry: &Entry) -> Result<Unit> {
    let mut options = Options::default();
    options.script(matches!(entry, Entry::Body));
    let mut diagnostics = Diagnostics::without_warnings();
    let built = rune::prepare(sources)
        .with_context(context)
        .with_options(&options)
        .with_diagnostics(&mut diagnostics)
        .build();
    built.map_err(|error| {
        let mut report = Buffer::ansi();
        match diagnostics.emit(&mut report, sources) {
            Ok(()) => anyhow!("{error}\n{}", String::from_utf8_lossy(report.as_slice())),
            Err(emit) => Error::from(emit).context(error),
        }
    })
}

/// `error` with the lines of the script it passed through.
fn runtime_error(error: &VmError, sources: &Sources) -> Error {
    let mut report = Buffer::ansi();
    match error.emit(&mut report, sources) {
        Ok(()) => anyhow!("{error}\n{}", String::from_utf8_lossy(report.as_slice())),
        Err(emit) => Error::from(emit).context(error.to_string()),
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
