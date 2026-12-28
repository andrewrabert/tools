//! Besides the globals of every template, `DATA` is the object being rendered.
mod cli;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, IsTerminal, Write};
use std::process::ExitCode;

use anyhow::{Context, Error, Result, bail};
use bertbox_core::jinja;
use minijinja::value::ValueKind;
use minijinja::{Error as MError, Template, Value, context};
use serde::{Deserialize, Deserializer};

use crate::atomic_write;
use crate::source::Source;
use crate::tools::Tool;
pub use crate::tools::minijinja::cli::Minijinja;

const TEMP_PREFIX: &str = ".minijinja-";

impl Tool for Minijinja {
    const ABOUT: &'static str = "Render a Jinja template";

    fn run(self) -> Result<ExitCode> {
        match run(self) {
            Ok(()) => Ok(ExitCode::SUCCESS),
            Err(error) => {
                print_error(&error);
                Ok(ExitCode::FAILURE)
            }
        }
    }
}

fn run(args: Minijinja) -> Result<()> {
    let defines = Value::from(
        args.defines
            .into_iter()
            .map(|define| (define.name, define.value))
            .collect::<BTreeMap<_, _>>(),
    );

    let cwd = std::env::current_dir().context("locating the current directory")?;
    let mut env = jinja::environment(cwd.clone())?;
    let template_name = match (args.template_string, args.template) {
        (Some(source), _) => {
            env.add_template_owned(jinja::STRING_TEMPLATE, source)?;
            jinja::STRING_TEMPLATE.to_owned()
        }
        (None, Some(path)) => cwd.join(path).to_string_lossy().into_owned(),
        (None, None) => bail!("a template string or --template is required"),
    };

    let template = env.get_template(&template_name)?;
    let inputs: Vec<Source> = match (args.inputs.is_empty(), io::stdin().is_terminal()) {
        (true, true) => Vec::new(),
        (true, false) => vec![Source::Stdin],
        (false, true) => args.inputs.into_iter().map(Source::File).collect(),
        (false, false) => bail!("--input cannot be used when stdin is not a terminal"),
    };
    match args.output {
        None => render(&template, &defines, &inputs, &mut io::stdout().lock()),
        Some(path) => {
            let temp = atomic_write::sibling(TEMP_PREFIX, &path)?;
            let file =
                File::create(&temp).with_context(|| format!("writing {}", temp.display()))?;
            let mut out = BufWriter::new(file);
            render(&template, &defines, &inputs, &mut out)?;
            out.into_inner()
                .map_err(io::IntoInnerError::into_error)
                .with_context(|| format!("writing {}", temp.display()))?;
            atomic_write::replace(temp, &path)
        }
    }
}

fn render(
    template: &Template<'_, '_>,
    defines: &Value,
    inputs: &[Source],
    out: &mut impl Write,
) -> Result<()> {
    if inputs.is_empty() {
        template.render_captured_to(defines.clone(), &mut *out)?;
        out.flush()?;
        return Ok(());
    }
    for source in inputs {
        let reader = BufReader::new(source.open()?);
        let objects = serde_json::Deserializer::from_reader(reader).into_iter::<InputObject>();
        for (index, object) in objects.enumerate() {
            let InputObject(object) = object.with_context(|| {
                let name = match source {
                    Source::Stdin => "stdin".into(),
                    Source::File(path) => path.display().to_string(),
                };
                format!("reading object {} of {name}", index + 1)
            })?;
            let ctx = context! { DATA => object, ..defines.clone() };
            template.render_captured_to(ctx, &mut *out)?;
            out.flush()?;
        }
    }
    Ok(())
}

struct InputObject(Value);

impl<'de> Deserialize<'de> for InputObject {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if value.kind() != ValueKind::Map {
            return Err(serde::de::Error::custom(format!(
                "expected a JSON object, got {}",
                value.kind()
            )));
        }
        Ok(Self(value))
    }
}

fn print_error(err: &Error) {
    eprintln!("Error: {err}");
    if let Some(err) = err.downcast_ref::<MError>()
        && err.name().is_some()
    {
        eprintln!("{}", err.display_debug_info());
    }
    let mut source_opt = err.source();
    while let Some(source) = source_opt {
        eprintln!();
        eprintln!("caused by: {source}");
        if let Some(source) = source.downcast_ref::<MError>()
            && source.name().is_some()
        {
            eprintln!("{}", source.display_debug_info());
        }
        source_opt = source.source();
    }
}
