use std::fmt::Write;

use anyhow::Result;
use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema};

use crate::tools::claude_config::spec::{
    ARTIFACT_DIRS, CLAUDE_MD_FILENAME, KEYBINDINGS_FILENAME, MARKETPLACES_DIRNAME, MCP_DIRNAME,
    MarketplaceEntry, McpServer, PLUGINS_DIRNAME, PluginSpec, SPEC_FILENAME, Spec,
};
use crate::yaml;

struct YamlFile {
    path: String,
    schema: Schema,
}

impl YamlFile {
    fn of<T: JsonSchema>(path: String) -> Self {
        let schema = SchemaSettings::default()
            .with(|settings| {
                settings.inline_subschemas = true;
                settings.meta_schema = None;
            })
            .into_generator()
            .into_root_schema_for::<T>();
        Self { path, schema }
    }
}

pub fn text() -> Result<String> {
    let yaml_files = [
        YamlFile::of::<Spec>(SPEC_FILENAME.to_owned()),
        YamlFile::of::<McpServer>(format!("{MCP_DIRNAME}/<name>.yaml")),
        YamlFile::of::<MarketplaceEntry>(format!("{MARKETPLACES_DIRNAME}/<name>.yaml")),
        YamlFile::of::<PluginSpec>(format!("{PLUGINS_DIRNAME}/<name>.yaml")),
    ];
    let mut text = format!(
        "A spec directory describes a Claude Code setup: apply makes the Claude config directory \
         match it, and export writes one from it. Only {SPEC_FILENAME} is required.\n\n"
    );
    for file in &yaml_files {
        let description = file
            .schema
            .get("description")
            .and_then(|description| description.as_str())
            .unwrap_or_default();
        writeln!(text, "{}\n    {description}", file.path)?;
    }
    writeln!(
        text,
        "{CLAUDE_MD_FILENAME}, {KEYBINDINGS_FILENAME}\n    Copied into the Claude config \
         directory; apply removes the copy of a file the spec lacks."
    )?;
    let artifact_dirs: Vec<String> = ARTIFACT_DIRS.iter().map(|dir| format!("{dir}/")).collect();
    writeln!(
        text,
        "{}\n    Mirrored file for file into the Claude config directory.",
        artifact_dirs.join(", ")
    )?;
    for file in &yaml_files {
        write!(
            text,
            "\nThe JSON Schema of {}:\n\n{}",
            file.path,
            yaml::dump(&file.schema)?
        )?;
    }
    Ok(text)
}
