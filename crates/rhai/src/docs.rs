//! The reference of the modules a script can use, made from the documentation of their code.

use std::collections::HashMap;
use std::fmt::Write as _;

use serde::Deserialize;

use crate::{LogLevel, engine, modules};

/// What Rhai tells of the modules registered with an engine.
#[derive(Deserialize)]
struct Metadata {
    #[serde(default)]
    modules: HashMap<String, ModuleMetadata>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModuleMetadata {
    doc: Option<String>,
    #[serde(default)]
    custom_types: Vec<TypeMetadata>,
    #[serde(default)]
    functions: Vec<FunctionMetadata>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TypeMetadata {
    /// The Rust type, as `Dynamic::type_name` gives it.
    type_name: String,
    display_name: String,
    #[serde(default)]
    doc_comments: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FunctionMetadata {
    namespace: Namespace,
    name: String,
    #[serde(default)]
    params: Vec<ParamMetadata>,
    /// Absent for a function that returns nothing.
    return_type: Option<String>,
    #[serde(default)]
    doc_comments: Vec<String>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Namespace {
    /// Called through its module, as `module::function()`.
    Internal,
    /// Called as a method of its first parameter, as `value.function()`.
    Global,
}

#[derive(Deserialize)]
struct ParamMetadata {
    name: String,
    #[serde(rename = "type")]
    rust_type: String,
}

/// The name a script knows a Rust type by, as `type_of` gives it.
fn script_type(rust_type: &str) -> &str {
    let rust_type = rust_type
        .strip_prefix("Result<")
        .and_then(|outcome| outcome.strip_suffix(", Box<EvalAltResult>>"))
        .unwrap_or(rust_type);
    let rust_type = rust_type.strip_prefix("&mut ").unwrap_or(rust_type);
    match rust_type {
        "&str" | "String" | "ImmutableString" => "string",
        "i64" | "INT" => "int",
        "Dynamic" => "any",
        "Array" => "array",
        "Map" => "map",
        "Blob" => "blob",
        "Range<i64>" => "range",
        "RangeInclusive<i64>" => "range=",
        other => other,
    }
}

/// Doc comments as text, without their `///`.
fn prose(doc_comments: &[String]) -> String {
    doc_comments
        .iter()
        .flat_map(|comment| comment.lines())
        .map(|line| {
            let line = line.trim_start();
            let line = line
                .strip_prefix("///")
                .or_else(|| line.strip_prefix("//!"))
                .unwrap_or(line);
            line.strip_prefix(' ').unwrap_or(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The reference of every module of this crate, in Markdown.
///
/// # Panics
///
/// When Rhai's metadata is not as this reads it, which a test of this crate would find.
#[must_use]
pub fn docs() -> String {
    let metadata: Metadata = serde_json::from_str(
        &engine(None, LogLevel::default())
            .gen_fn_metadata_to_json(false)
            .expect("an engine's metadata is JSON"),
    )
    .expect("Rhai's metadata is as this module reads it");
    let mut docs = String::from(
        "# Modules of rhaix\n\nBesides Rhai's own: https://rhai.rs/book/ref/\n\n\
         A script started from a file imports its modules, such as `import \"lib/fs\" as fs;`, \
         from the directory that file is in.\n\n\
         A script writes with `stdout.writeln(\"text\")` and `stderr.writeln(\"text\")`, or logs with the `log` module; \
         Rhai's `print` and `debug` are disabled.\n\n\
         A script that finishes normally exits 0; one that throws exits 1. To fail with an error message, \
         call `stderr.writeln(\"text\")` or `log::error(\"text\")`, then `process::exit(1)`. \
         Rhai's built-in `exit(value)` instead returns `value` as the script's result and exits 0.\n",
    );
    for (name, module) in modules() {
        let Some(metadata) = metadata.modules.get(name) else {
            continue;
        };
        let display_name = |rust_type: &str| {
            metadata
                .custom_types
                .iter()
                .find(|custom| custom.type_name == rust_type)
                .map_or_else(
                    || script_type(rust_type).to_owned(),
                    |custom| custom.display_name.clone(),
                )
        };
        let _ = write!(docs, "\n## {name}\n\n");
        if let Some(doc) = &metadata.doc {
            let _ = writeln!(docs, "{}\n", prose(std::slice::from_ref(doc)));
        }
        for custom in &metadata.custom_types {
            let _ = writeln!(
                docs,
                "- type `{}`: {}",
                custom.display_name,
                prose(&custom.doc_comments).replace('\n', "\n  ")
            );
        }
        for (constant, value) in module.iter_var() {
            let _ = writeln!(
                docs,
                "- `{name}::{constant}`: {}",
                display_name(value.type_name())
            );
        }
        let mut functions: Vec<_> = metadata.functions.iter().collect();
        // The functions of the module, then the methods and properties of each of its types.
        functions.sort_by_key(|function| {
            let receiver = (function.namespace == Namespace::Global)
                .then(|| {
                    function
                        .params
                        .first()
                        .map(|param| script_type(&param.rust_type))
                })
                .flatten();
            (receiver, function.name.trim_start_matches("get$"))
        });
        for function in functions {
            let returned = function
                .return_type
                .as_deref()
                .map(script_type)
                .filter(|returned| *returned != "()");
            let parameters = |params: &[ParamMetadata]| {
                params
                    .iter()
                    .map(|param| format!("{}: {}", param.name, script_type(&param.rust_type)))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let signature = match (&function.namespace, function.params.split_first()) {
                (Namespace::Global, Some((receiver, rest))) => {
                    let receiver = script_type(&receiver.rust_type);
                    function.name.strip_prefix("get$").map_or_else(
                        || format!("{receiver}.{}({})", function.name, parameters(rest)),
                        |property| format!("{receiver}.{property}"),
                    )
                }
                _ => format!(
                    "{name}::{}({})",
                    function.name,
                    parameters(&function.params)
                ),
            };
            let signature = returned.map_or_else(
                || signature.clone(),
                |returned| format!("{signature} -> {returned}"),
            );
            let _ = writeln!(docs, "- `{signature}`");
            let doc = prose(&function.doc_comments);
            if !doc.is_empty() {
                let _ = writeln!(docs, "  {}", doc.replace('\n', "\n  "));
            }
        }
    }
    docs
}
