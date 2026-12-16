mod cli;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use monty::MontyRun;
use monty_types::{
    CompileOptions, ExcType, MontyException, MontyObject, PrintWriter, PrintWriterCallback,
    ResourceLimits, ResourceTracker,
};

use crate::source::Source;
use crate::tools::Tool;
pub use crate::tools::monty::cli::Monty;
use crate::tools::monty::cli::{Timeout, Variable};

impl Tool for Monty {
    fn run(self) -> ExitCode {
        match run(self) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                match error.downcast_ref::<MontyException>() {
                    Some(exception) => eprintln!("{exception}"),
                    None => eprintln!("Error: {error:?}"),
                }
                ExitCode::FAILURE
            }
        }
    }
}

fn run(args: Monty) -> Result<()> {
    let program = match (args.code, args.script) {
        (Some(code), _) => Program {
            name: "<string>".to_owned(),
            code,
        },
        (None, Some(Source::File(path))) => Program::read(&Source::File(path))?,
        (None, Some(Source::Stdin) | None) => {
            if io::stdin().is_terminal() {
                bail!("a FILE or --code is required when stdin is a terminal");
            }
            Program::read(&Source::Stdin)?
        }
    };
    let value = program.run(args.variables, args.timeout)?;
    let mut stdout = io::stdout().lock();
    if value != MontyObject::none() {
        writeln!(stdout, "{value}")?;
    }
    stdout.flush()?;
    Ok(())
}

/// Python code, under the name its tracebacks give it.
struct Program {
    name: String,
    code: String,
}

impl Program {
    fn read(source: &Source) -> Result<Self> {
        let name = match source {
            Source::Stdin => "<stdin>".to_owned(),
            Source::File(path) => path.display().to_string(),
        };
        let mut code = String::new();
        source
            .open()?
            .read_to_string(&mut code)
            .with_context(|| format!("reading {name}"))?;
        Ok(Self { name, code })
    }

    /// Runs in the sandbox, giving the value of the last expression; a variable defined twice
    /// keeps its last value.
    fn run(
        self,
        variables: Vec<Variable>,
        timeout: Option<Timeout>,
    ) -> Result<MontyObject, MontyException> {
        let (names, values) = variables
            .into_iter()
            .map(|variable| (variable.name, variable.value))
            .collect::<BTreeMap<_, _>>()
            .into_iter()
            .unzip();
        let limits = timeout.map_or_else(ResourceLimits::default, |Timeout(duration)| {
            ResourceLimits::default().max_feed_duration(duration)
        });
        MontyRun::new(self.code, &self.name, names, CompileOptions::default())?.run(
            values,
            ResourceTracker::new(limits),
            PrintWriter::Callback(&mut Printed),
        )
    }
}

/// What a program prints, on bertbox's own stdout and stderr. A failed write, such as to a closed
/// pipe, raises `OSError` in the program.
struct Printed;

impl PrintWriterCallback for Printed {
    fn stdout_write(&mut self, output: Cow<'_, str>) -> Result<(), MontyException> {
        io::stdout()
            .write_all(output.as_bytes())
            .map_err(|error| os_error(&error))
    }

    fn stdout_push(&mut self, end: char) -> Result<(), MontyException> {
        write!(io::stdout(), "{end}").map_err(|error| os_error(&error))
    }

    fn stderr_write(&mut self, output: Cow<'_, str>) -> Result<(), MontyException> {
        io::stderr()
            .write_all(output.as_bytes())
            .map_err(|error| os_error(&error))
    }

    fn stderr_push(&mut self, end: char) -> Result<(), MontyException> {
        write!(io::stderr(), "{end}").map_err(|error| os_error(&error))
    }
}

fn os_error(error: &io::Error) -> MontyException {
    MontyException::new(ExcType::OSError, Some(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evaluate(code: &str, variables: &[&str], timeout: Option<&str>) -> Result<String> {
        let program = Program {
            name: "<string>".to_owned(),
            code: code.to_owned(),
        };
        let variables = variables
            .iter()
            .map(|definition| definition.parse())
            .collect::<Result<_>>()?;
        let timeout = timeout.map(str::parse).transpose()?;
        Ok(program.run(variables, timeout)?.py_repr())
    }

    #[test]
    fn gives_the_last_expression() {
        assert_eq!(evaluate("x = 2\nx ** 10", &[], None).unwrap(), "1024");
    }

    #[test]
    fn defines_variables() {
        assert_eq!(
            evaluate(
                "[text, data]",
                &["text=a=1", r#"data:={"b": [1, 2.5, null, true]}"#],
                None
            )
            .unwrap(),
            "['a=1', {'b': [1, 2.5, None, True]}]"
        );
        assert_eq!(evaluate("x", &["x=1", "x=2"], None).unwrap(), "'2'");
    }

    #[test]
    fn rejects_invalid_variables() {
        for definition in ["x", "1x=2", "=2", "x:=nope", "x:=18446744073709551615"] {
            assert!(definition.parse::<Variable>().is_err(), "{definition}");
        }
    }

    #[test]
    fn stops_at_the_timeout() {
        let error = evaluate("while True: pass", &[], Some("50ms")).unwrap_err();
        assert!(error.to_string().contains("TimeoutError"), "{error}");
    }

    #[test]
    fn cannot_read_files() {
        assert!(evaluate("open('/etc/hostname').read()", &[], None).is_err());
    }
}
