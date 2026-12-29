//! YAML values in scripts.

use rhai::plugin::{Dynamic, EvalAltResult, Module, export_module, exported_module};

/// YAML as Rhai maps, arrays, strings, numbers, booleans and () for null.
/// Comments, tags, anchors and formatting are not preserved when writing.
#[export_module]
mod functions {
    use serde::ser::Error as _;

    use crate::error::Error;

    /// Parse one YAML document. Mapping keys are read as strings; complex keys are unsupported.
    /// Integers outside Rhai's signed 64-bit range become floats and may lose precision.
    /// Example: `let config = yaml::parse(files::read("config.yaml"));`
    #[rhai_fn(return_raw)]
    pub fn parse(text: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        Ok(serde_saphyr::from_str(text).map_err(Error::YamlParse)?)
    }

    /// Serialize a value as YAML. Throws for unsupported script types.
    /// Example: `files::write_atomic("config.yaml", yaml::text(config));`
    #[rhai_fn(return_raw)]
    pub fn text(value: Dynamic) -> Result<String, Box<EvalAltResult>> {
        let value = rhai::serde::from_dynamic::<crate::value::Value>(&value)
            .map_err(serde_saphyr::ser::Error::custom)
            .map_err(Error::YamlWrite)?;
        Ok(serde_saphyr::to_string(&value).map_err(Error::YamlWrite)?)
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
    fn parses_and_writes_values() {
        run(r#"
            let value = yaml::parse("name: test\nitems: [1, true, null, 2.5]\nnested: {key: value}");
            assert_eq(value.name, "test");
            assert_eq(value.items, [1, true, (), 2.5]);
            assert_eq(value.nested.key, "value");
            assert_eq(yaml::parse(yaml::text(value)), value);
            for scalar in [(), true, 42, 2.5, "null", [1, 2], #{}] {
                assert_eq(yaml::parse(yaml::text(scalar)), scalar);
            }
            assert_eq(yaml::parse("a: &a [1, 2]\nb: *a").b, [1, 2]);
        "#).unwrap();
    }

    #[test]
    fn errors_can_be_caught() {
        run(r#"
            for input in ["a: [", "? [a, b]\n: value", "---\na\n---\nb"] {
                let caught = false;
                try { yaml::parse(input); } catch (error) {
                    caught = error.contains("parsing YAML");
                }
                assert(caught);
            }
            let caught = false;
            try { yaml::text(ini::format()); } catch (error) {
                caught = error.contains("writing YAML");
            }
            assert(caught);
        "#)
        .unwrap();
    }
}
