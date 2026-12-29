use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};

use anyhow::{Context, Result};
use bertbox_rhai::Purpose;

use crate::{atomic_write, completions::Shell, source::Source};

use super::{Script, cli::Completions};

/// What makes the shell ask the script what could come next on its command line.
fn generate(shell: Shell, script: &Script) -> Result<Vec<u8>> {
    let command = script.command(Purpose::Running)?;
    let mut output = Vec::new();
    shell.try_register(&command, &mut output)?;
    Ok(output)
}

/// What could come next after `words`, the script's command line so far, as the shell reads it.
fn answer(shell: Shell, script: &Script, words: Vec<OsString>) -> Result<Vec<u8>> {
    let mut command = script.command(Purpose::Completing)?;
    command.set_bin_name(command.get_name().to_owned());
    command.build();
    let mut output = Vec::new();
    shell.try_complete(&mut command, words, &mut output)?;
    Ok(output)
}

/// Answers the shell that asks what could come next after `asked`: `--`, then the words of the
/// script's command line so far. Asked nothing, tells the shell how to ask.
pub fn complete(shell: Shell, script: &Script, mut asked: Vec<OsString>) -> Result<()> {
    // SAFETY: no other thread exists yet. What the script starts is not being completed.
    unsafe { env::remove_var(Shell::ASKING) };
    if asked.first().is_some_and(|word| word == "--") {
        asked.remove(0);
    }
    let answered = if asked.is_empty() {
        generate(shell, script)?
    } else {
        answer(shell, script, asked)?
    };
    let mut stdout = io::stdout().lock();
    stdout.write_all(&answered)?;
    stdout.flush()?;
    Ok(())
}

pub fn run(args: Completions) -> Result<()> {
    let script = Script::read(&Source::File(args.file), Vec::new())?;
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
        }
    }

    /// What fish is answered after the words.
    fn answered(script: &Script, words: &[&str]) -> String {
        let words = words.iter().map(OsString::from).collect();
        String::from_utf8(answer(Shell::Fish, script, words).unwrap()).unwrap()
    }

    #[test]
    fn completes_an_argument_to_what_its_closure_returns() {
        let script = script(
            r#"
            fn command() {
                cli::command("backup")
                    .arg(cli::arg("target").value_candidates(|| ["home", "host", "media"]))
            }
            fn main(args) { command().try_get_matches_from(args).get_one("target") }
        "#,
        );
        assert_eq!(answered(&script, &["backup", "ho"]), "home\nhost\n");
        let matches = script
            .command(Purpose::Running)
            .unwrap()
            .try_get_matches_from(["backup", "elsewhere"])
            .unwrap();
        assert_eq!(
            matches.get_one::<String>("target").map(String::as_str),
            Some("elsewhere")
        );
    }

    #[test]
    fn completes_flags_and_nested_commands_without_calling_main() {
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
        assert!(generated.starts_with("#compdef backup\n"), "{generated}");
        assert!(generated.contains(r#"COMPLETE="zsh""#), "{generated}");
        let generated = String::from_utf8(generate(Shell::Fish, &script).unwrap()).unwrap();
        assert!(
            generated.contains("--command backup") && generated.contains("COMPLETE=fish backup"),
            "{generated}"
        );
        for (words, expected) in [
            (vec!["backup", ""], "restore"),
            (vec!["backup", "--"], "--verbose\tShow progress"),
            (vec!["backup", "restore", "--"], "--destination"),
            (vec!["backup", "restore", "--"], "--help\tPrint help"),
        ] {
            let answered = answered(&script, &words);
            assert!(
                answered.lines().any(|line| line == expected),
                "missing {expected}: {answered}"
            );
        }
        let matches = script
            .command(Purpose::Running)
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
        let script = Script::read(&Source::File(file), Vec::new()).unwrap();
        let generated = String::from_utf8(generate(Shell::Zsh, &script).unwrap()).unwrap();
        assert!(generated.starts_with("#compdef backup\n"));
        assert!(answered(&script, &["backup", "--"]).contains("--verbose"));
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
