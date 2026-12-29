//! Codex plugin lifecycle commands.
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::spec;

pub fn validate(config: &toml::Table) -> Result<()> {
    for (key, value) in entries(config, "marketplaces")? {
        spec::name(key)?;
        let value = value.as_table().context("marketplace must be a mapping")?;
        let kind = value.get("source_type").and_then(toml::Value::as_str);
        if !matches!(kind, Some("git" | "local")) {
            bail!("marketplaces/{key}: source_type must be git or local");
        }
        let source = value
            .get("source")
            .and_then(toml::Value::as_str)
            .filter(|s| !s.is_empty())
            .with_context(|| format!("marketplaces/{key}: source is required"))?;
        if kind == Some("local") && !Path::new(source).is_absolute() {
            bail!("marketplaces/{key}: local source must be an absolute path");
        }
    }
    for (key, value) in entries(config, "plugins")? {
        selector(key)?;
        let value = value.as_table().context("plugin must be a mapping")?;
        if value.get("enabled").is_some_and(|v| !v.is_bool()) {
            bail!("plugins/{key}: enabled must be boolean");
        }
    }
    Ok(())
}

fn selector(value: &str) -> Result<()> {
    spec::name(value)?;
    if value != "_default" {
        let (plugin, marketplace) = value
            .split_once('@')
            .context("plugin filename must be PLUGIN@MARKETPLACE.yaml")?;
        spec::name(plugin)?;
        spec::name(marketplace)?;
        if marketplace.contains('@') {
            bail!("plugin selector has more than one @: {value}");
        }
    }
    Ok(())
}

fn entries<'a>(
    config: &'a toml::Table,
    section: &str,
) -> Result<Vec<(&'a String, &'a toml::Value)>> {
    match config.get(section) {
        None => Ok(Vec::new()),
        Some(value) => Ok(value
            .as_table()
            .with_context(|| format!("{section} must be a mapping"))?
            .iter()
            .collect()),
    }
}

pub fn installed(config: &toml::Table) -> Result<BTreeSet<String>> {
    Ok(entries(config, "plugins")?
        .into_iter()
        .filter(|(name, _)| *name != "_default")
        .map(|(name, _)| name.clone())
        .collect())
}

pub fn commands(previous: &toml::Table, next: &toml::Table) -> Result<Vec<Vec<String>>> {
    let mut commands = Vec::new();
    for plugin in installed(previous)?.difference(&installed(next)?) {
        commands.push(vec!["plugin".into(), "remove".into(), plugin.clone()]);
    }
    for (name, value) in entries(next, "marketplaces")? {
        if value.get("source_type").and_then(toml::Value::as_str) == Some("git") {
            commands.push(vec![
                "plugin".into(),
                "marketplace".into(),
                "upgrade".into(),
                name.clone(),
            ]);
        }
    }
    for plugin in installed(next)? {
        commands.push(vec!["plugin".into(), "add".into(), plugin]);
    }
    Ok(commands)
}

pub fn run(home: &Path, args: &[String]) -> Result<()> {
    let status = Command::new("codex")
        .args(args)
        .env("CODEX_HOME", home)
        .current_dir(home)
        .status()
        .context("running codex")?;
    if !status.success() {
        bail!(
            "codex {} failed ({status}); setup may be partially applied; retry apply",
            args.join(" ")
        );
    }
    Ok(())
}

#[derive(Deserialize)]
struct Inventory {
    installed: Vec<Installed>,
}

#[derive(Deserialize)]
struct Installed {
    #[serde(rename = "pluginId")]
    id: String,
    enabled: bool,
}

pub fn export(home: &Path, config: &mut toml::Table) -> Result<()> {
    let output = Command::new("codex")
        .args(["plugin", "list", "--json"])
        .env("CODEX_HOME", home)
        .current_dir(home)
        .output()
        .context("listing installed Codex plugins")?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() || stderr.contains("failed to list") {
        bail!("could not export a complete plugin inventory: {stderr}");
    }
    add_inventory(&output.stdout, config)
}

pub fn add_inventory(bytes: &[u8], config: &mut toml::Table) -> Result<()> {
    let inventory: Inventory =
        serde_json::from_slice(bytes).context("invalid codex plugin list --json output")?;
    for plugin in inventory.installed {
        selector(&plugin.id)?;
        let table = config
            .entry("plugins")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .context("plugins must be a mapping")?;
        table.entry(plugin.id).or_insert_with(|| {
            toml::Value::Table(toml::Table::from_iter([(
                "enabled".into(),
                toml::Value::Boolean(plugin.enabled),
            )]))
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_disabled_plugins_removes_only_old_owned_plugins_and_refreshes_git() {
        let old = toml::from_str("[plugins.'old@catalog']\nenabled=true").unwrap();
        let next = toml::from_str("[marketplaces.catalog]\nsource_type='git'\nsource='https://example.com/repo'\nref='abc'\n[marketplaces.local]\nsource_type='local'\nsource='/local'\n[plugins.'new@catalog']\nenabled=false\n[plugins._default]\nenabled=false").unwrap();
        validate(&next).unwrap();
        let commands = commands(&old, &next).unwrap();
        assert_eq!(
            commands,
            vec![
                vec!["plugin", "remove", "old@catalog"],
                vec!["plugin", "marketplace", "upgrade", "catalog"],
                vec!["plugin", "add", "new@catalog"],
            ]
        );
        assert_eq!(next["marketplaces"]["catalog"]["ref"].as_str(), Some("abc"));
    }

    #[test]
    fn inventory_preserves_explicit_settings_and_adds_remote_installs() {
        let mut config = toml::from_str("[plugins.'demo@catalog']\nenabled=false").unwrap();
        add_inventory(br#"{"installed":[{"pluginId":"demo@catalog","enabled":true},{"pluginId":"remote@remote","enabled":true}]}"#, &mut config).unwrap();
        assert_eq!(
            config["plugins"]["demo@catalog"]["enabled"].as_bool(),
            Some(false)
        );
        assert_eq!(
            config["plugins"]["remote@remote"]["enabled"].as_bool(),
            Some(true)
        );
    }
}
