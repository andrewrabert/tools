//! Definition resolution for one host.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::files::{self, File, Snapshot};

pub const FILENAME: &str = "codex-config.yaml";
pub const RESOURCES: [(&str, &str); 4] = [
    ("mcp", "mcp_servers"),
    ("providers", "model_providers"),
    ("marketplaces", "marketplaces"),
    ("plugins", "plugins"),
];

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    #[serde(default)]
    settings: Map<String, Value>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Host {
    settings: Map<String, Value>,
    mcp: BTreeMap<String, Map<String, Value>>,
    providers: BTreeMap<String, Map<String, Value>>,
    profiles: BTreeMap<String, Map<String, Value>>,
    marketplaces: BTreeMap<String, Map<String, Value>>,
    plugins: BTreeMap<String, Map<String, Value>>,
}

#[derive(Debug)]
pub struct Definition {
    pub config: toml::Table,
    pub files: Snapshot,
}

pub fn name(value: &str) -> Result<()> {
    if value.is_empty()
        || value.starts_with('.')
        || value.contains(['/', '\\', '\0'])
        || value.chars().any(char::is_control)
    {
        bail!("name must be a nonempty filename without a leading dot: {value:?}");
    }
    Ok(())
}

pub fn read_yaml(path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let value =
        crate::yaml::load(&text).with_context(|| format!("invalid YAML: {}", path.display()))?;
    if !value.is_object() {
        bail!("expected YAML mapping: {}", path.display());
    }
    Ok(value)
}

pub fn table(value: &Map<String, Value>) -> Result<toml::Table> {
    let value: toml::Table = serde_json::from_value(Value::Object(value.clone()))
        .context("settings must be representable as TOML (null is not supported)")?;
    toml::to_string_pretty(&value).context("settings must be representable as TOML")?;
    Ok(value)
}

pub fn merge(base: &mut toml::Table, overrides: toml::Table) {
    for (key, value) in overrides {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(current)), toml::Value::Table(value)) => merge(current, value),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

pub fn definitions(root: &Path, directory: &str) -> Result<BTreeMap<String, toml::Table>> {
    let mut result = BTreeMap::new();
    let directory = root.join(directory);
    if !directory.try_exists()? {
        return Ok(result);
    }
    files::checked_source(root, &directory)?;
    for entry in fs::read_dir(&directory)? {
        let path = entry?.path();
        if path.extension().is_none_or(|ext| ext != "yaml") {
            continue;
        }
        let key = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("non-UTF-8 resource name")?;
        name(key)?;
        files::checked_source(root, &path)?;
        let value = read_yaml(&path)?;
        let mapping = value.as_object().context("expected mapping")?;
        result.insert(
            key.to_owned(),
            table(mapping).with_context(|| path.display().to_string())?,
        );
    }
    Ok(result)
}

fn layer(
    resources: &mut BTreeMap<String, toml::Table>,
    overrides: BTreeMap<String, Map<String, Value>>,
) -> Result<()> {
    for (key, value) in overrides {
        name(&key)?;
        merge(resources.entry(key).or_default(), table(&value)?);
    }
    Ok(())
}

fn resource_table(values: BTreeMap<String, toml::Table>) -> toml::Value {
    toml::Value::Table(
        values
            .into_iter()
            .map(|(key, value)| (key, toml::Value::Table(value)))
            .collect(),
    )
}

fn settings(mapping: &Map<String, Value>) -> Result<toml::Table> {
    for (_, section) in RESOURCES {
        if mapping.contains_key(section) {
            bail!(
                "settings.{section} is reserved; use the resource directory or host resource mapping"
            );
        }
    }
    if mapping.contains_key("profiles") {
        bail!("use profiles/<name>.yaml for named profiles");
    }
    if mapping.contains_key("projects") {
        bail!("project trust is machine-local and cannot be managed");
    }
    if mapping.get("hooks").and_then(|v| v.get("state")).is_some() {
        bail!("hooks.state is machine-local and cannot be managed");
    }
    table(mapping)
}

impl Definition {
    pub fn load(root: &Path, host: &str) -> Result<Self> {
        name(host)?;
        let source = root.join(FILENAME);
        files::checked_source(root, &source)?;
        let spec: Spec = serde_json::from_value(read_yaml(&source)?)?;
        let host_path = root.join("hosts").join(format!("{host}.yaml"));
        let host_spec: Host = if host_path.try_exists()? {
            files::checked_source(root, &host_path)?;
            serde_json::from_value(read_yaml(&host_path)?)?
        } else {
            Host::default()
        };
        let mut config = settings(&spec.settings)?;
        merge(&mut config, settings(&host_spec.settings)?);
        let overrides = [
            host_spec.mcp,
            host_spec.providers,
            host_spec.marketplaces,
            host_spec.plugins,
        ];
        for ((directory, section), overrides) in RESOURCES.into_iter().zip(overrides) {
            let mut resources = definitions(root, directory)?;
            layer(&mut resources, overrides)?;
            if !resources.is_empty() {
                config.insert(section.to_owned(), resource_table(resources));
            }
        }
        validate_resources(&config)?;
        let mut files = files::artifacts(root)?;
        let host_dir = root.join("hosts").join(host);
        if host_dir.try_exists()? {
            files::checked_source(root, &host_dir)?;
            for (path, mut file) in files::artifacts(&host_dir)? {
                if path == Path::new("AGENTS.md")
                    && let Some(shared) = files.get(&path)
                {
                    let shared = std::str::from_utf8(&shared.data)?;
                    let local = std::str::from_utf8(&file.data)?;
                    file.data = format!(
                        "{}\n\n{}",
                        shared.trim_end_matches('\n'),
                        local.trim_start_matches('\n')
                    )
                    .into_bytes();
                }
                files.insert(path, file);
            }
        }
        let mut profiles = definitions(root, "profiles")?;
        layer(&mut profiles, host_spec.profiles)?;
        for (name, profile) in profiles {
            files.insert(
                PathBuf::from(format!("{name}.config.toml")),
                File::generated(toml::to_string_pretty(&profile)?.into_bytes()),
            );
        }
        validate_artifacts(&files)?;
        Ok(Self { config, files })
    }
}

pub fn validate_resources(config: &toml::Table) -> Result<()> {
    if let Some(servers) = config.get("mcp_servers").and_then(toml::Value::as_table) {
        for (name, server) in servers {
            let server = server.as_table().context("MCP server must be a mapping")?;
            let command = server.get("command").and_then(toml::Value::as_str);
            let url = server.get("url").and_then(toml::Value::as_str);
            if command.is_some() == url.is_some() || command.or(url).is_some_and(str::is_empty) {
                bail!("mcp/{name}: exactly one nonempty command or url is required");
            }
        }
    }
    super::plugins::validate(config)
}

fn validate_artifacts(files: &Snapshot) -> Result<()> {
    for (path, file) in files {
        if path == Path::new("hooks.json") {
            let _: Map<String, Value> =
                serde_json::from_slice(&file.data).context("invalid hooks.json object")?;
        }
        if path.starts_with("agents") && path.extension().is_some_and(|e| e == "toml") {
            let agent: toml::Table = toml::from_str(std::str::from_utf8(&file.data)?)?;
            for field in ["name", "description", "developer_instructions"] {
                if agent
                    .get(field)
                    .and_then(toml::Value::as_str)
                    .is_none_or(str::is_empty)
                {
                    bail!("{}: nonempty {field} is required", path.display());
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(entries: &[(&str, &str)]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (path, text) in entries {
            let path = root.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        root
    }

    #[test]
    fn host_overrides_nested_settings_resources_and_artifacts() {
        let root = tree(&[
            (
                FILENAME,
                "settings:\n  model: base\n  tui: {theme: dark, status_line: [model, tokens]}\n",
            ),
            (
                "mcp/demo.yaml",
                "command: demo\nargs: [mcp]\nenabled: true\n",
            ),
            ("profiles/review.yaml", "model_reasoning_effort: high\n"),
            (
                "hosts/box.yaml",
                "settings:\n  tui: {status_line: [model]}\nmcp:\n  demo: {enabled: false}\nprofiles:\n  review: {model: reviewer}\n",
            ),
            ("hosts/other.yaml", "invalid: ignored\n"),
            ("AGENTS.md", "shared\n\n"),
            ("hosts/box/AGENTS.md", "\nlocal\n"),
            ("hooks/script.sh", "shared"),
            ("hosts/box/hooks/script.sh", "local"),
        ]);
        let definition = Definition::load(root.path(), "box").unwrap();
        assert_eq!(definition.config["tui"]["theme"].as_str(), Some("dark"));
        assert_eq!(
            definition.config["tui"]["status_line"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            definition.config["mcp_servers"]["demo"]["command"].as_str(),
            Some("demo")
        );
        assert_eq!(
            definition.config["mcp_servers"]["demo"]["enabled"].as_bool(),
            Some(false)
        );
        assert_eq!(
            definition.files[Path::new("AGENTS.md")].data,
            b"shared\n\nlocal\n"
        );
        assert_eq!(
            definition.files[Path::new("hooks/script.sh")].data,
            b"local"
        );
        let profile: toml::Table = toml::from_str(
            std::str::from_utf8(&definition.files[Path::new("review.config.toml")].data).unwrap(),
        )
        .unwrap();
        assert_eq!(profile["model"].as_str(), Some("reviewer"));
        assert_eq!(profile["model_reasoning_effort"].as_str(), Some("high"));
    }

    #[test]
    fn invalid_definitions_fail_before_rendering() {
        for source in [
            "unknown: true",
            "settings: {model: null}",
            "settings: {projects: {}}",
            "settings: {mcp_servers: {}}",
            "settings: {hooks: {state: {}}}",
        ] {
            let root = tree(&[(FILENAME, source)]);
            assert!(Definition::load(root.path(), "box").is_err(), "{source}");
        }
        let root = tree(&[
            (FILENAME, "settings: {}"),
            ("mcp/demo.yaml", "command: demo\nurl: https://example.com"),
        ]);
        assert!(Definition::load(root.path(), "box").is_err());
    }

    #[test]
    fn source_links_cannot_escape_the_definition() {
        let root = tree(&[(FILENAME, "settings: {}")]);
        let outside = tree(&[("SKILL.md", "outside")]);
        fs::create_dir(root.path().join("skills")).unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("skills/linked")).unwrap();
        assert!(Definition::load(root.path(), "box").is_err());
        for host in ["../escape", "/absolute", "", ".", "a\\b"] {
            assert!(Definition::load(root.path(), host).is_err());
        }
    }
}
