use std::fs;
use std::io::{self, Write};

use anyhow::{Context, Result};
use bertbox_rhai::LogLevel;

use crate::{atomic_write, completions::Shell, source::Source};

use super::{Script, cli::Completions};

fn generate(shell: Shell, script: &Script) -> Result<Vec<u8>> {
    let mut command = script.command()?;
    command.set_bin_name(command.get_name().to_owned());
    command.build();
    let mut output = Vec::new();
    shell.try_generate(&command, &mut output)?;
    Ok(output)
}

pub fn run(args: Completions) -> Result<()> {
    let script = Script::read(&Source::File(args.file), Vec::new(), LogLevel::default())?;
    let generated = generate(args.shell, &script)?;
    if let Some(path) = args.output {
        let temp = atomic_write::sibling(".rhaix-", &path)?;
        fs::write(&temp, generated).with_context(|| format!("writing {}", path.display()))?;
        atomic_write::replace(temp, &path)?;
    } else {
        let mut stdout = io::stdout().lock();
        stdout.write_all(&generated)?;
        stdout.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::rhaix::Entry;

    fn script(code: &str) -> Script {
        Script {
            code: code.to_owned(),
            file: None,
            entry: Entry::Main(Vec::new()),
            log_level: LogLevel::default(),
        }
    }

    #[test]
    fn generates_flags_and_nested_commands_without_calling_main() {
        let script = script(
            r#"
            fn command() {
                cli::command("backup")
                    .arg(cli::arg("verbose").short('v').long("verbose")
                        .help("Show progress").action(cli::SET_TRUE))
                    .subcommand(cli::command("restore")
                        .arg(cli::arg("destination").long("destination")))
            }
            fn main(args) { throw "main must not run"; }
        "#,
        );
        let generated = String::from_utf8(generate(Shell::Zsh, &script).unwrap()).unwrap();
        for expected in [
            "#compdef backup\n",
            "--verbose",
            "Show progress",
            "restore",
            "--destination",
            "--help",
        ] {
            assert!(
                generated.contains(expected),
                "missing {expected}: {generated}"
            );
        }
        let generated = String::from_utf8(generate(Shell::Fish, &script).unwrap()).unwrap();
        for expected in [
            "complete -c backup",
            "-l verbose",
            "Show progress",
            "restore",
            "-l destination",
            "-l help",
        ] {
            assert!(
                generated.contains(expected),
                "missing {expected}: {generated}"
            );
        }
        let matches = script
            .command()
            .unwrap()
            .try_get_matches_from(["backup", "--verbose", "restore", "--destination", "/tmp"])
            .unwrap();
        assert!(matches.get_flag("verbose"));
        assert_eq!(matches.subcommand_name(), Some("restore"));
    }

    #[test]
    fn initializes_imports_and_constants_relative_to_the_script() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(
            directory.path().join("shared.rhai"),
            r#"
            const OPTION = "verbose";
            fn option() { cli::arg(global::OPTION).long(global::OPTION).action(cli::SET_TRUE) }
        "#,
        )
        .unwrap();
        let file = directory.path().join("backup.rhai");
        fs::write(
            &file,
            r#"#!/usr/bin/env -S rhaix run
            import "shared" as common;
            const NAME = "backup";
            fn command() { cli::command(global::NAME).arg(common::option()) }
            fn main(args) { throw "main must not run"; }
        "#,
        )
        .unwrap();
        let script = Script::read(&Source::File(file), Vec::new(), LogLevel::default()).unwrap();
        let generated = String::from_utf8(generate(Shell::Zsh, &script).unwrap()).unwrap();
        assert!(generated.starts_with("#compdef backup\n"));
        assert!(generated.contains("--verbose"));
    }

    #[test]
    fn rejects_missing_invalid_and_failing_declarations() {
        for (code, expected) in [
            ("fn main() {}", "require fn command() with no parameters"),
            (
                "fn command(args) {}",
                "require fn command() with no parameters",
            ),
            ("fn command() { 42 }", "must return a cli::Command"),
            (r#"fn command() { throw "broken"; }"#, "broken"),
            (
                r#"throw "init failed"; fn command() { cli::command("backup") }"#,
                "init failed",
            ),
            (
                r#"fn command() { cli::command("backup").arg(cli::arg("a").long("same")).arg(cli::arg("b").long("same")) }"#,
                "declared twice",
            ),
            (
                r#"fn command() { cli::command("backup").subcommand(cli::command("restore").arg(cli::arg("help"))) }"#,
                "in the way of --help",
            ),
        ] {
            let error = generate(Shell::Zsh, &script(code)).unwrap_err();
            assert!(format!("{error:#}").contains(expected), "{error:#}");
        }
    }

    #[test]
    fn writes_only_completions_and_preserves_the_file_on_failure() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("backup.rhai");
        let output = directory.path().join("_backup");
        fs::write(
            &file,
            r#"
            stdout.writeln("initializing backup");
            fn command() {
                terminal::println("declaring backup");
                cli::command("backup")
            }
            fn main(args) { throw "main must not run"; }
        "#,
        )
        .unwrap();
        let args = || Completions {
            shell: Shell::Zsh,
            file: file.clone(),
            output: Some(output.clone()),
        };
        run(args()).unwrap();
        let generated = fs::read_to_string(&output).unwrap();
        assert!(generated.starts_with("#compdef backup\n"));
        assert!(!generated.contains("initializing backup"));
        assert!(!generated.contains("declaring backup"));
        fs::write(&file, "fn command() { 42 }").unwrap();
        assert!(run(args()).is_err());
        assert_eq!(fs::read_to_string(&output).unwrap(), generated);
    }
}
