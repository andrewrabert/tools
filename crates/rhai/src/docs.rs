//! The reference of the modules a script can use, made from the documentation of their code
//! and shown as `docs.md.j2` lays it out.

use minijinja::Environment;
use minijinja::syntax::SyntaxConfig;
use minijinja::value::Serde;
use rhai::Module;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::{Purpose, engine, modules};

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

/// Ordered, which orders the functions of one name: Rhai gives its functions in no order.
#[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord)]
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

/// The reference of the modules a script can use, which its template shows as Markdown.
#[derive(Serialize)]
struct Reference {
    modules: Vec<ModuleReference>,
}

/// A module as a script knows it.
#[derive(Serialize)]
struct ModuleReference {
    name: &'static str,
    doc: Option<String>,
    types: Vec<TypeReference>,
    constants: Vec<ConstantReference>,
    /// The functions of the module, then the methods and properties of each of its types.
    functions: Vec<FunctionReference>,
}

#[derive(Serialize)]
struct TypeReference {
    name: String,
    doc: String,
}

#[derive(Serialize)]
struct ConstantReference {
    name: String,
    #[serde(rename = "type")]
    script_type: String,
}

#[derive(Serialize)]
struct FunctionReference {
    /// How a script calls it, and what that gives.
    signature: String,
    doc: String,
}

impl ModuleReference {
    fn new(name: &'static str, module: &Module, metadata: &ModuleMetadata) -> Self {
        let mut functions: Vec<_> = metadata.functions.iter().collect();
        functions.sort_by_key(|function| {
            let receiver = (function.namespace == Namespace::Global)
                .then(|| function.params.first())
                .flatten()
                .map(|param| script_type(&param.rust_type));
            let name = function.name.trim_start_matches("get$");
            (receiver, name, &function.params)
        });
        Self {
            name,
            doc: metadata
                .doc
                .as_ref()
                .map(|doc| prose(std::slice::from_ref(doc))),
            types: metadata
                .custom_types
                .iter()
                .map(|custom| TypeReference {
                    name: custom.display_name.clone(),
                    doc: prose(&custom.doc_comments),
                })
                .collect(),
            constants: module
                .iter_var()
                .map(|(constant, value)| ConstantReference {
                    name: constant.to_owned(),
                    script_type: metadata
                        .custom_types
                        .iter()
                        .find(|custom| custom.type_name == value.type_name())
                        .map_or_else(
                            || script_type(value.type_name()).to_owned(),
                            |custom| custom.display_name.clone(),
                        ),
                })
                .collect(),
            functions: functions
                .into_iter()
                .map(|function| FunctionReference {
                    signature: function.signature(name),
                    doc: prose(&function.doc_comments),
                })
                .collect(),
        }
    }
}

impl FunctionMetadata {
    /// How a script calls the function of the module of that name, and what that gives.
    fn signature(&self, module: &str) -> String {
        let parameters = |params: &[ParamMetadata]| {
            params
                .iter()
                .map(|param| format!("{}: {}", param.name, script_type(&param.rust_type)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let call = match (&self.namespace, self.params.split_first()) {
            (Namespace::Global, Some((receiver, rest))) => {
                let receiver = script_type(&receiver.rust_type);
                self.name.strip_prefix("get$").map_or_else(
                    || format!("{receiver}.{}({})", self.name, parameters(rest)),
                    |property| format!("{receiver}.{property}"),
                )
            }
            _ => format!("{module}::{}({})", self.name, parameters(&self.params)),
        };
        match self.return_type.as_deref().map(script_type) {
            Some(returned) if returned != "()" => format!("{call} -> {returned}"),
            _ => call,
        }
    }
}

/// The reference of every module of this crate, in Markdown: what `DOCS` has to be.
pub fn docs() -> String {
    let metadata: Metadata = serde_json::from_str(
        &engine(None, Purpose::Running)
            .gen_fn_metadata_to_json(false)
            .expect("an engine's metadata is JSON"),
    )
    .expect("Rhai's metadata is as this module reads it");
    let modules = modules()
        .into_iter()
        .filter_map(|(name, module)| {
            Some(ModuleReference::new(
                name,
                &module,
                metadata.modules.get(name)?,
            ))
        })
        .collect();
    let mut templates = Environment::new();
    templates.set_syntax(
        SyntaxConfig::builder()
            .trim_blocks(true)
            .keep_trailing_newline(true)
            .build()
            .expect("the syntax of Jinja as it is"),
    );
    templates
        .render_str(include_str!("docs.md.j2"), Serde(Reference { modules }))
        .expect("the template shows the reference")
}
