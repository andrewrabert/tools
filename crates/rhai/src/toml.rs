//! TOML values in scripts.

use rhai::plugin::{Dynamic, EvalAltResult, Module, export_module, exported_module};
use rhai::{Array, Map};

fn dynamic(value: toml::Value) -> Dynamic {
    match value {
        toml::Value::String(value) => value.into(),
        toml::Value::Integer(value) => value.into(),
        toml::Value::Float(value) => value.into(),
        toml::Value::Boolean(value) => value.into(),
        toml::Value::Datetime(value) => value.to_string().into(),
        toml::Value::Array(values) => values.into_iter().map(dynamic).collect::<Array>().into(),
        toml::Value::Table(values) => values
            .into_iter()
            .map(|(key, value)| (key.into(), dynamic(value)))
            .collect::<Map>()
            .into(),
    }
}

/// TOML tables as Rhai maps, with arrays, strings, numbers and booleans.
/// Comments and formatting are not preserved when writing.
#[export_module]
mod functions {
    use serde::ser::Error as _;

    use crate::error::Error;

    /// Parse a TOML document. Dates and times become strings; writing them produces quoted strings.
    /// Example: `let config = toml::parse(files::read("config.toml"));`
    #[rhai_fn(return_raw)]
    pub fn parse(text: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        Ok(super::dynamic(
            toml::from_str(text).map_err(Error::TomlParse)?,
        ))
    }

    /// Serialize a map as TOML. Throws for (), unsupported script types or a non-map root.
    /// Example: `files::write_atomic("config.toml", toml::text(config));`
    #[rhai_fn(return_raw)]
    pub fn text(value: Dynamic) -> Result<String, Box<EvalAltResult>> {
        let value = rhai::serde::from_dynamic::<crate::value::Value>(&value)
            .map_err(toml::ser::Error::custom)
            .map_err(Error::TomlWrite)?;
        Ok(toml::to_string_pretty(&value).map_err(Error::TomlWrite)?)
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}

#[cfg(test)]
mod tests {
    fn run(code: &str) -> Result<(), Box<rhai::EvalAltResult>> {
        crate::engine(None, crate::LogLevel::default()).run(&format!(
            r#"fn assert(ok) {{ if !ok {{ throw "assertion failed"; }} }}
               fn assert_eq(actual, expected) {{ if actual != expected {{
                   throw `expected ${{expected}}, got ${{actual}}`;
               }} }}
               {code}"#
        ))
    }

    #[test]
    fn parses_and_writes_tables() {
        run(r#"
            let value = toml::parse("name = 'test'\nitems = [1, 2]\n[nested]\nenabled = true\nratio = 2.5");
            assert_eq(value.name, "test");
            assert_eq(value.items, [1, 2]);
            assert_eq(value.nested, #{enabled: true, ratio: 2.5});
            assert_eq(toml::parse(toml::text(value)), value);
            assert_eq(toml::parse(""), #{});
            assert_eq(toml::parse(toml::text(#{})), #{});
            let dates = toml::parse("date = 2026-12-19\ntime = 12:34:56\nstamp = 2026-12-19T12:34:56Z");
            assert_eq(dates.date, "2026-12-19");
            assert_eq(dates.time, "12:34:56");
            assert_eq(dates.stamp, "2026-12-19T12:34:56Z");
            assert_eq(toml::parse(toml::text(dates)), dates);
        "#).unwrap();
    }

    #[test]
    fn errors_can_be_caught() {
        run(r#"
            let caught = false;
            try { toml::parse("a = ["); } catch (error) {
                caught = error.contains("parsing TOML");
            }
            assert(caught);
            for value in [(), 1, [1, 2], #{value: ()}, #{value: ini::format()}] {
                caught = false;
                try { toml::text(value); } catch (error) {
                    caught = error.contains("writing TOML");
                }
                assert(caught);
            }
        "#)
        .unwrap();
    }
}
