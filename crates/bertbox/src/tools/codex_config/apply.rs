//! Managed setup reconciliation.
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use super::files::{self, File};
use super::plugins;
use super::spec::{self, Definition};

const MANIFEST: &str = "codex-config-state.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    config: toml::Table,
    files: BTreeSet<PathBuf>,
}

impl State {
    fn read(home: &Path) -> Result<Self> {
        let Some(data) = files::optional(&home.join(MANIFEST))? else {
            return Ok(Self::default());
        };
        let state: Self =
            serde_json::from_slice(&data).context("invalid codex-config-state.json")?;
        for path in &state.files {
            files::managed_path(path)?;
        }
        if state.config.contains_key("projects")
            || state
                .config
                .get("hooks")
                .and_then(|v| v.get("state"))
                .is_some()
        {
            bail!("ownership manifest contains machine-local state");
        }
        plugins::validate(&state.config)?;
        Ok(state)
    }

    fn write(&self, home: &Path) -> Result<()> {
        File::generated(serde_json::to_vec_pretty(self)?).write(&home.join(MANIFEST))
    }
}

fn remove_owned(config: &mut toml::Table, owned: &toml::Table) {
    for (key, value) in owned {
        if spec::RESOURCES.iter().any(|(_, section)| section == key)
            && let (Some(current), Some(owned)) = (
                config.get_mut(key).and_then(toml::Value::as_table_mut),
                value.as_table(),
            )
        {
            for name in owned.keys() {
                current.remove(name);
            }
            if current.is_empty() {
                config.remove(key);
            }
            continue;
        }
        if let (Some(toml::Value::Table(current)), toml::Value::Table(owned)) =
            (config.get_mut(key), value)
        {
            remove_owned(current, owned);
            if current.is_empty() {
                config.remove(key);
            }
        } else {
            config.remove(key);
        }
    }
}

fn merge_config(current: &mut toml::Table, desired: &toml::Table) {
    for (_, section) in spec::RESOURCES {
        if let (Some(existing), Some(desired)) = (
            current.get_mut(section).and_then(toml::Value::as_table_mut),
            desired.get(section).and_then(toml::Value::as_table),
        ) {
            for name in desired.keys() {
                existing.remove(name);
            }
        }
    }
    spec::merge(current, desired.clone());
}

pub fn run(definition: &Definition, home: &Path, dry_run: bool) -> Result<()> {
    apply(definition, home, dry_run, &mut |args| {
        plugins::run(home, args)
    })
}

fn apply(
    definition: &Definition,
    home: &Path,
    dry_run: bool,
    command: &mut dyn FnMut(&[String]) -> Result<()>,
) -> Result<()> {
    let old = State::read(home)?;
    let mut current = files::toml_file(&home.join("config.toml"))?;
    let next = State {
        config: definition.config.clone(),
        files: definition.files.keys().cloned().collect(),
    };
    let commands = plugins::commands(&old.config, &next.config)?;
    let stale: Vec<_> = old.files.difference(&next.files).collect();
    files::safe_destination(&home.join("config.toml"))?;
    files::safe_destination(&home.join(MANIFEST))?;
    for path in old.files.union(&next.files) {
        files::managed_path(path)?;
        files::safe_destination(&home.join(path))?;
    }
    remove_owned(&mut current, &old.config);
    merge_config(&mut current, &next.config);
    let rendered = toml::to_string_pretty(&current)?;
    let config_changed =
        !File::generated(rendered.as_bytes().to_vec()).matches(&home.join("config.toml"))?;
    if config_changed {
        println!("Write config.toml");
    }
    for (path, file) in &definition.files {
        if !file.matches(&home.join(path))? {
            println!("Write {}", path.display());
        }
    }
    for path in &stale {
        println!("Remove {}", path.display());
    }
    for args in &commands {
        println!("codex {}", args.join(" "));
    }
    if dry_run {
        return Ok(());
    }

    let mut pending = State {
        config: old.config.clone(),
        files: old.files.union(&next.files).cloned().collect(),
    };
    spec::merge(&mut pending.config, next.config.clone());
    pending.write(home)?;
    for (path, file) in &definition.files {
        file.write(&home.join(path))?;
    }
    File::generated(rendered.into_bytes()).write(&home.join("config.toml"))?;
    for args in &commands {
        command(args)?;
    }
    for path in stale {
        let path = home.join(path);
        if path.try_exists()? {
            fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    let mut current = files::toml_file(&home.join("config.toml"))?;
    remove_owned(&mut current, &pending.config);
    merge_config(&mut current, &next.config);
    File::generated(toml::to_string_pretty(&current)?.into_bytes())
        .write(&home.join("config.toml"))?;
    next.write(home)?;
    println!("Applied Codex definition");
    Ok(())
}

pub fn update(home: &Path, dry_run: bool) -> Result<()> {
    let state = State::read(home)?;
    if !home.join(MANIFEST).is_file() {
        bail!("no managed setup; run codex-config apply DIR first");
    }
    for args in plugins::commands(&state.config, &state.config)? {
        println!("codex {}", args.join(" "));
        if !dry_run {
            plugins::run(home, &args)?;
        }
    }
    if !dry_run {
        let mut current = files::toml_file(&home.join("config.toml"))?;
        merge_config(&mut current, &state.config);
        File::generated(toml::to_string_pretty(&current)?.into_bytes())
            .write(&home.join("config.toml"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::files::Snapshot;
    use super::*;

    fn definition(config: &str, files: &[(&str, &str)]) -> Definition {
        Definition {
            config: toml::from_str(config).unwrap(),
            files: files
                .iter()
                .map(|(path, text)| {
                    (
                        PathBuf::from(path),
                        File::generated(text.as_bytes().to_vec()),
                    )
                })
                .collect(),
        }
    }

    #[test]
    fn reconciles_owned_leaves_and_files_preserving_local_state() {
        let home = tempfile::tempdir().unwrap();
        fs::write(
            home.path().join("config.toml"),
            "[projects.local]\ntrust_level='trusted'\n[tui]\ntheme='dark'\n",
        )
        .unwrap();
        fs::write(home.path().join("auth.json"), "private").unwrap();
        let first = definition(
            "model='first'\n[tui]\nstatus_line=['model']",
            &[("AGENTS.md", "hello"), ("skills/demo/SKILL.md", "demo")],
        );
        apply(&first, home.path(), false, &mut |_| {
            panic!("no commands expected")
        })
        .unwrap();
        let second = definition("model='second'", &[]);
        apply(&second, home.path(), false, &mut |_| {
            panic!("no commands expected")
        })
        .unwrap();
        let config = files::toml_file(&home.path().join("config.toml")).unwrap();
        assert_eq!(config["model"].as_str(), Some("second"));
        assert_eq!(config["tui"]["theme"].as_str(), Some("dark"));
        assert!(config["tui"].get("status_line").is_none());
        assert_eq!(
            config["projects"]["local"]["trust_level"].as_str(),
            Some("trusted")
        );
        assert_eq!(
            fs::read_to_string(home.path().join("auth.json")).unwrap(),
            "private"
        );
        assert!(!home.path().join("AGENTS.md").exists());
        assert!(!home.path().join("skills/demo/SKILL.md").exists());
    }

    #[test]
    fn dry_run_does_not_create_home_or_spawn_commands() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("absent");
        let config = definition(
            "[plugins.'demo@catalog']\nenabled=false",
            &[("AGENTS.md", "hi")],
        );
        apply(&config, &home, true, &mut |_| {
            panic!("dry run must not spawn")
        })
        .unwrap();
        assert!(!home.exists());
    }

    #[test]
    fn failed_install_keeps_ownership_for_retry_and_disabled_state_is_restored() {
        let home = tempfile::tempdir().unwrap();
        let config = definition(
            "[plugins.'demo@catalog']\nenabled=false",
            &[("AGENTS.md", "hi")],
        );
        let result = apply(&config, home.path(), false, &mut |_| bail!("offline"));
        assert!(result.is_err());
        assert!(
            State::read(home.path())
                .unwrap()
                .files
                .contains(Path::new("AGENTS.md"))
        );
        apply(&config, home.path(), false, &mut |_| {
            fs::write(
                home.path().join("config.toml"),
                "[plugins.'demo@catalog']\nenabled=true",
            )?;
            Ok(())
        })
        .unwrap();
        let current = files::toml_file(&home.path().join("config.toml")).unwrap();
        assert_eq!(
            current["plugins"]["demo@catalog"]["enabled"].as_bool(),
            Some(false)
        );
    }

    #[test]
    fn rejects_symlink_destinations_before_any_changes() {
        let home = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), home.path().join("skills")).unwrap();
        let config = definition("model='test'", &[("skills/demo/SKILL.md", "hi")]);
        assert!(apply(&config, home.path(), false, &mut |_| Ok(())).is_err());
        assert!(!home.path().join(MANIFEST).exists());
        assert!(!outside.path().join("demo").exists());
    }

    #[test]
    fn rejects_manifest_path_traversal() {
        let home = tempfile::tempdir().unwrap();
        fs::write(
            home.path().join(MANIFEST),
            r#"{"config":{},"files":["../outside"]}"#,
        )
        .unwrap();
        let definition = Definition {
            config: toml::Table::new(),
            files: Snapshot::new(),
        };
        assert!(apply(&definition, home.path(), false, &mut |_| Ok(())).is_err());
    }

    #[test]
    fn replaces_a_managed_server_as_a_whole_and_keeps_unmanaged_servers() {
        let home = tempfile::tempdir().unwrap();
        fs::write(
            home.path().join("config.toml"),
            "[mcp_servers.demo]\ncommand='old'\nargs=['mcp']\n[mcp_servers.other]\ncommand='other'",
        )
        .unwrap();
        let config = definition("[mcp_servers.demo]\nurl='https://example.com/mcp'", &[]);
        apply(&config, home.path(), false, &mut |_| Ok(())).unwrap();
        let current = files::toml_file(&home.path().join("config.toml")).unwrap();
        assert!(current["mcp_servers"]["demo"].get("command").is_none());
        assert!(current["mcp_servers"]["demo"].get("args").is_none());
        let config = definition("", &[]);
        apply(&config, home.path(), false, &mut |_| Ok(())).unwrap();
        let current = files::toml_file(&home.path().join("config.toml")).unwrap();
        assert!(current["mcp_servers"].get("demo").is_none());
        assert_eq!(
            current["mcp_servers"]["other"]["command"].as_str(),
            Some("other")
        );
    }
}
