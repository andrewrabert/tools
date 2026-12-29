//! Flattening an installed Codex setup into a definition.
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::json;

use super::files::{self, File, Snapshot};
use super::plugins;
use super::spec::{self, FILENAME, RESOURCES};

pub fn run(home: &Path, destination: &Path, force: bool, dry_run: bool) -> Result<()> {
    check_destination(home, destination, force)?;
    let mut config = files::toml_file(&home.join("config.toml"))?;
    if !home.join("config.toml").is_file() {
        bail!("no config.toml in {}", home.display());
    }
    plugins::export(home, &mut config)?;
    let snapshot = capture(home, config)?;
    write(&snapshot, destination, force, dry_run)
}

fn resolved(path: &Path) -> Result<PathBuf> {
    if path.try_exists()? {
        return fs::canonicalize(path).map_err(Into::into);
    }
    let path = std::path::absolute(path)?;
    let parent = path.parent().context("path has no parent")?;
    Ok(resolved(parent)?.join(path.file_name().context("path has no filename")?))
}

fn check_destination(home: &Path, destination: &Path, force: bool) -> Result<()> {
    let home = resolved(home)?;
    let destination = resolved(destination)?;
    if destination.starts_with(&home) || home.starts_with(&destination) {
        bail!("export directory must not overlap CODEX_HOME");
    }
    if destination.join("hosts").try_exists()? {
        bail!(
            "export is flattened; use a directory without hosts/ to preserve your host definitions"
        );
    }
    if !force && destination.try_exists()? && fs::read_dir(&destination)?.next().is_some() {
        bail!(
            "export directory is not empty (use --force): {}",
            destination.display()
        );
    }
    Ok(())
}

fn insert_yaml(
    snapshot: &mut Snapshot,
    path: PathBuf,
    value: &impl serde::Serialize,
) -> Result<()> {
    snapshot.insert(
        path,
        File::generated(crate::yaml::dump_sorted(&serde_json::to_value(value)?)?.into_bytes()),
    );
    Ok(())
}

fn capture(home: &Path, mut config: toml::Table) -> Result<Snapshot> {
    let mut snapshot = files::artifacts(home)?;
    config.remove("projects");
    if let Some(hooks) = config.get_mut("hooks").and_then(toml::Value::as_table_mut) {
        hooks.remove("state");
        if hooks.is_empty() {
            config.remove("hooks");
        }
    }
    for (directory, section) in RESOURCES {
        if let Some(value) = config.remove(section) {
            for (name, value) in value
                .as_table()
                .with_context(|| format!("{section} must be a table"))?
            {
                spec::name(name)?;
                insert_yaml(
                    &mut snapshot,
                    PathBuf::from(directory).join(format!("{name}.yaml")),
                    value,
                )?;
            }
        }
    }
    if let Some(profiles) = config.remove("profiles") {
        for (name, value) in profiles.as_table().context("profiles must be a table")? {
            spec::name(name)?;
            insert_yaml(
                &mut snapshot,
                PathBuf::from("profiles").join(format!("{name}.yaml")),
                value,
            )?;
        }
    }
    for entry in fs::read_dir(home)? {
        let path = entry?.path();
        let Some(name) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(".config.toml"))
        else {
            continue;
        };
        spec::name(name)?;
        files::checked_source(home, &path)?;
        let target = PathBuf::from("profiles").join(format!("{name}.yaml"));
        if snapshot.contains_key(&target) {
            bail!("profile {name} exists as both a legacy table and a profile file");
        }
        insert_yaml(&mut snapshot, target, &files::toml_file(&path)?)?;
    }
    insert_yaml(
        &mut snapshot,
        PathBuf::from(FILENAME),
        &json!({"settings": config}),
    )?;
    Ok(snapshot)
}

fn previous(destination: &Path) -> Result<Snapshot> {
    let mut files = files::artifacts(destination)?;
    for directory in ["mcp", "providers", "profiles", "plugins", "marketplaces"] {
        let path = destination.join(directory);
        if !path.try_exists()? {
            continue;
        }
        for entry in fs::read_dir(path)? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "yaml") {
                files.insert(
                    path.strip_prefix(destination)?.to_owned(),
                    File::read(&path)?,
                );
            }
        }
    }
    if destination.join(FILENAME).try_exists()? {
        files.insert(
            PathBuf::from(FILENAME),
            File::read(&destination.join(FILENAME))?,
        );
    }
    Ok(files)
}

fn write(snapshot: &Snapshot, destination: &Path, force: bool, dry_run: bool) -> Result<()> {
    let old = previous(destination)?;
    for path in snapshot.keys().chain(old.keys()) {
        let target = destination.join(path);
        files::safe_destination(&target)?;
        if !force && target.try_exists()? {
            bail!("path exists (use --force): {}", target.display());
        }
    }
    for path in snapshot.keys() {
        println!("Export {}", path.display());
    }
    for path in old.keys().filter(|path| !snapshot.contains_key(*path)) {
        println!("Remove {}", path.display());
    }
    if dry_run {
        return Ok(());
    }
    for (path, file) in snapshot {
        file.write(&destination.join(path))?;
    }
    for path in old.keys().filter(|path| !snapshot.contains_key(*path)) {
        fs::remove_file(destination.join(path))?;
    }
    println!("Exported Codex definition to {}", destination.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_round_trips_all_local_resources_without_trust_or_credentials() {
        let home = tempfile::tempdir().unwrap();
        for (path, text) in [
            ("AGENTS.md", "Shared instructions\n"),
            (
                "skills/demo/SKILL.md",
                "---\nname: demo\ndescription: demo\n---\n",
            ),
            (
                "rules/default.rules",
                "prefix_rule(pattern=[\"git\"], decision=\"allow\")\n",
            ),
            ("hooks/script.sh", "#!/bin/sh\nexit 0\n"),
            ("hooks.json", "{\"hooks\":{}}"),
            ("review.config.toml", "model_reasoning_effort='high'"),
            ("auth.json", "secret"),
            ("skills/.system/builtin/SKILL.md", "system"),
        ] {
            let path = home.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let original: toml::Table = toml::from_str("model='example'\n[projects.local]\ntrust_level='trusted'\n[hooks.state.test]\ntrusted_hash='local'\n[mcp_servers.demo]\ncommand='demo'\n[model_providers.local]\nname='Local'\n[plugins.'demo@catalog']\nenabled=false\n").unwrap();
        let snapshot = capture(home.path(), original).unwrap();
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("definition");
        write(&snapshot, &destination, false, false).unwrap();
        let config = spec::Definition::load(&destination, "box").unwrap();
        assert_eq!(config.config["model"].as_str(), Some("example"));
        assert!(config.config.get("projects").is_none());
        assert!(config.config.get("hooks").is_none());
        assert_eq!(
            config.config["plugins"]["demo@catalog"]["enabled"].as_bool(),
            Some(false)
        );
        assert!(config.files.contains_key(Path::new("review.config.toml")));
        assert!(config.files.contains_key(Path::new("hooks/script.sh")));
        assert!(!destination.join("auth.json").exists());
        assert!(!destination.join("skills/.system").exists());
    }

    #[test]
    fn force_prunes_obsolete_definitions_and_dry_run_writes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("out");
        let mut snapshot = Snapshot::new();
        insert_yaml(
            &mut snapshot,
            PathBuf::from(FILENAME),
            &json!({"settings":{}}),
        )
        .unwrap();
        write(&snapshot, &destination, false, true).unwrap();
        assert!(!destination.exists());
        fs::create_dir_all(destination.join("mcp")).unwrap();
        fs::write(destination.join("mcp/stale.yaml"), "command: stale").unwrap();
        write(&snapshot, &destination, true, false).unwrap();
        assert!(!destination.join("mcp/stale.yaml").exists());
        assert!(write(&snapshot, &destination, false, false).is_err());
    }
}
