use std::sync::Arc;

use rune::runtime::Value;
use rune::{Diagnostics, Source, Sources, Vm};

use crate::{DOCS, Scripts, context};

/// Runs a script whose `main` gives a `Result`, giving the debug form of its error.
fn run(code: &str) -> Result<(), String> {
    let context = context(&Scripts::default()).unwrap();
    let mut sources = Sources::new();
    sources.insert(Source::memory(code).unwrap()).unwrap();
    let mut diagnostics = Diagnostics::without_warnings();
    let unit = rune::prepare(&mut sources)
        .with_context(&context)
        .with_diagnostics(&mut diagnostics)
        .build()
        .map_err(|error| format!("{error}: {:?}\n{code}", diagnostics.diagnostics()))?;
    let mut vm = Vm::new(Arc::new(context.runtime().unwrap()), Arc::new(unit));
    let value = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(vm.execute(["main"], ()).unwrap().async_complete())
        .into_result()
        .map_err(|error| format!("{error}\n{code}"))?;
    vm.with(|| {
        rune::from_value::<Result<Value, Value>>(value)
            .unwrap()
            .map(|_| ())
            .map_err(|error| format!("{error:?}"))
    })
}

/// Runs `body` with `root` the path of an empty directory.
fn run_in_directory(body: &str) -> Result<(), String> {
    run(&format!(
        "use process::{{Command, Output}};
        pub async fn main() {{
            let directory = temp::Directory::new()?;
            let root = directory.path;
            {body}
            Ok(())
        }}"
    ))
}

#[test]
fn runs_the_examples_of_the_docs() {
    let mut examples = DOCS.split("```rune\n").skip(1).peekable();
    assert!(examples.peek().is_some());
    for example in examples {
        let (code, _) = example.split_once("```").unwrap();
        run(code).unwrap();
    }
}

#[test]
fn says_what_failed_and_why() {
    for (body, reason) in [
        (
            r#"files::read("/no/such")?;"#,
            "reading /no/such: No such file or directory",
        ),
        (
            r#"Command::new("no-such-program", [])?.run().await?;"#,
            "running no-such-program: No such file or directory",
        ),
        (
            r#"Command::new("sh", ["-c", "echo why >&2; exit 4"])?.stderr(Output::Capture).run().await?;"#,
            "sh -c 'echo why >&2; exit 4' exited with 4: why",
        ),
        (r"files::set_mode(root, 0o100000)?;", "is not a file mode"),
        (r#"regex::Regex::new("a(b")?;"#, "unclosed group"),
        (
            r#"ini::Format::new().parse("a=1\n[b")?;"#,
            "not INI: line 2",
        ),
        (
            r#"date::Date::parse("2024-02-30")?;"#,
            "\"2024-02-30\" is not a date: ",
        ),
        (
            r#"date::Zoned::parse("2024-02-03T04:05:06")?;"#,
            "is not a date and time with an offset: ",
        ),
        (
            r#"date::Date::parse("9999-12-31")?.add_days(1)?;"#,
            "going past the dates there are: ",
        ),
        (
            r#"env::read_file("/no/such")?;"#,
            "reading environment variables from /no/such: ",
        ),
        (
            r#"jinja::render("a\n{{ missing }}", #{})?;"#,
            "(in <string>:2)",
        ),
        (
            r#"jinja::Templates::new("/no/such")?;"#,
            "opening /no/such: No such file",
        ),
        (r#"json::from_string("[1")?;"#, "not JSON: EOF"),
        ("json::to_string(main)?;", "cannot be written as JSON: "),
        (r#"toml::from_string("a = [1")?;"#, "not TOML: "),
        ("toml::to_string([1])?;", "cannot be written as TOML: "),
        (r#"yaml::from_string("a: [1")?;"#, "not YAML: "),
        ("yaml::to_string(main)?;", "cannot be written as YAML: "),
        (
            r#"env::set("A=B", "1")?;"#,
            "cannot name an environment variable",
        ),
        (
            r#"Command::new("printf", ["\\377"])?.capture().await?;"#,
            "is not UTF-8",
        ),
    ] {
        let error = run_in_directory(body).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn panics_on_output_that_was_not_captured() {
    let error = run_in_directory(r#"Command::new("true", [])?.run().await?.stdout;"#).unwrap_err();
    assert!(error.contains("stdout was not captured"), "{error}");
}

#[test]
fn exchanges_more_than_a_pipe_holds() {
    run_in_directory(
        r#"
        let big = path::join(root, "big")?;
        Command::new("truncate", ["-s", "1M", big])?.run().await?;
        let bytes = files::read_bytes(big)?;
        let echoed = Command::new("cat", [])?.stdin(bytes).stdout(Output::CaptureBytes).run().await?;
        assert_eq!(echoed.stdout.len(), 1048576);
        // One that does not read its stdin.
        Command::new("true", [])?.stdin(bytes).run().await?;
        "#,
    )
    .unwrap();
}

#[test]
fn gives_the_exit_code_of_a_signal() {
    run_in_directory(
        r#"
        let killed = Command::new("sh", ["-c", "kill -TERM $$"])?.allow_failure().run().await?;
        assert_eq!(killed.exit_code, 143);
        "#,
    )
    .unwrap();
}

#[test]
fn replaces_a_file_but_keeps_its_mode() {
    run_in_directory(
        r#"
        let secret = path::join(root, "secret")?;
        files::write(secret, "old")?;
        files::set_mode(secret, 0o600)?;
        files::write_atomic(secret, "new")?;
        assert_eq!(files::read(secret)?, "new");
        assert_eq!(files::mode(secret)?, 0o600);
        assert_eq!(directory::list(root)?, [secret]);
        "#,
    )
    .unwrap();
}

#[test]
fn never_replaces_or_deletes_the_wrong_thing() {
    run_in_directory(
        r#"
        let kept = path::join(root, "kept")?;
        let link = path::join(root, "link")?;
        directory::create(kept)?;
        symlink::create(link, kept)?;
        assert!(symlink::replace(kept, "/").is_err());
        assert!(symlink::create(link, "/").is_err());
        assert!(directory::delete(link).is_err());
        assert!(files::delete(kept).is_err());
        assert_eq!(directory::list(root)?, [kept, link]);
        "#,
    )
    .unwrap();
}

#[test]
fn deletes_what_is_temporary() {
    run(r"
        fn made() {
            let directory = temp::Directory::new()?;
            let file = temp::File::new()?;
            Ok([directory.path, file.path])
        }
        pub fn main() {
            for path in made()? {
                assert!(path::kind(path)?.is_none());
            }
            Ok(())
        }
        ")
    .unwrap();
}

#[test]
fn stops_the_script_on_wrong_arguments() {
    for (arguments, reason) in [
        (r#"["--nope"]"#, "unexpected argument '--nope'"),
        ("[]", "<FROM>"),
        (r#"["a", "b", "c"]"#, "unexpected argument 'c'"),
        (r#"["--help"]"#, "Usage: copy [OPTIONS] <FROM> [TO]"),
    ] {
        let error = run(&format!(
            r#"pub fn main() {{
                cli::Command::new("copy", "Copy")
                    .flag("force", "Replace")
                    .required("from", "Source")
                    .optional("to", "Destination")
                    .parse({arguments})?;
                Ok(())
            }}"#
        ))
        .unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn panics_on_a_mistaken_declaration() {
    for (declaration, reason) in [
        (r#".flag("a", "").option("a", "A", "")"#, "declared twice"),
        (
            r#".subcommand(Command::new("b", "").flag("a", "")).flag("a", "")"#,
            "declared twice",
        ),
        (
            r#".flag("a", "").subcommand(Command::new("b", "").flag("a", ""))"#,
            "declared twice",
        ),
        (
            r#".subcommand(Command::new("b", "")).subcommand(Command::new("b", ""))"#,
            "declared twice",
        ),
        (r#".flag("--a", "")"#, "cannot name an argument"),
        (r#".flag("help", "")"#, "cannot name an argument"),
        (
            r#".optional("a", "").required("b", "")"#,
            "cannot come after",
        ),
        (r#".rest("a", "").optional("b", "")"#, "cannot come after"),
        (
            r#".optional("a", "").subcommand(Command::new("b", ""))"#,
            "cannot have subcommands",
        ),
        (
            r#".subcommand(Command::new("b", "")).optional("a", "")"#,
            "cannot take",
        ),
        (r#".parse([])?.flag("a")"#, "no flag"),
        (r#".flag("a", "").parse([])?.value("a")"#, "with one value"),
        (".parse([])?.subcommand", "no subcommands"),
    ] {
        let error = run(&format!(
            r#"use cli::Command;
            pub fn main() {{
                let _ = Command::new("test", ""){declaration};
                Ok(())
            }}"#
        ))
        .unwrap_err();
        assert!(error.contains(reason), "{declaration}: {error}");
    }
}

#[test]
fn names_a_nested_subcommand_by_its_path() {
    run(
        r#"use cli::Command;
        pub fn main() {
            let add = Command::new("add", "").required("name", "");
            let git = Command::new("git", "").subcommand(Command::new("remote", "").subcommand(add));
            let args = ["remote", "add", "origin"];
            let given = git.parse(args)?;
            assert_eq!(given.subcommand, "remote add");
            assert_eq!(given.value("name"), Some(args[2]));
            Ok(())
        }"#,
    )
    .unwrap();
}

#[test]
fn keeps_the_order_of_an_ini_file() {
    run(r#"
        pub fn main() {
            let format = ini::Format::new().separators([":", "="]).spaces_around_separator(true);
            let ini = format.parse("top=0\n[a]\n1=x\n2=x\n3=x\nbare\nempty=\n[b]\n[c]\n[d]\n")?;
            ini.remove("a", "1");
            ini.remove_section("b");
            ini.remove_section("missing");
            ini.set("", "last", "1");
            assert_eq!(ini.keys("a"), ["2", "3", "bare", "empty"]);
            assert_eq!(
                format.text(ini)?,
                "top : 0\nlast : 1\n[a]\n2 : x\n3 : x\nbare\nempty :\n[c]\n[d]\n",
            );
            Ok(())
        }"#)
    .unwrap();
}

#[test]
fn ignores_the_case_of_an_ini_file_when_told_to() {
    run(r#"
        pub fn main() {
            let format = ini::Format::new().case_sensitive(false);
            let ini = format.parse("[A]\nKey=Value\nOther=1\n")?;
            assert_eq!(ini.get("a", "KEY"), Some("Value"));
            ini.remove("A", "OTHER");
            assert_eq!(ini.keys("A"), ["key"]);
            // One format read, another written.
            let mixed = ini::Format::new().parse("[A]\nKey=1\n")?;
            assert_eq!(format.text(mixed)?, "[A]\nKey=1\n");
            Ok(())
        }"#)
    .unwrap();
}

#[test]
fn never_writes_an_ini_file_that_reads_differently() {
    for (section, key, value) in [
        ("a", "k", "1\\nother=2"),
        ("a", "k", " padded"),
        ("a", "k", "1 # note"),
        ("a", "k=1", "2"),
        ("a", "#k", "1"),
        ("a", "[k]", "1"),
        ("a]\\n[b", "k", "1"),
    ] {
        let error = run(&format!(
            r#"pub fn main() {{
                let format = ini::Format::new();
                let ini = format.parse("")?;
                ini.set("{section}", "{key}", "{value}");
                format.text(ini)?;
                Ok(())
            }}"#
        ))
        .unwrap_err();
        assert!(error.contains("would not read back the same"), "{error}");
    }
}

#[test]
fn panics_on_a_mistaken_ini_format() {
    for (declaration, reason) in [
        (r#"separators(["=="])"#, "not a single character"),
        ("separators([])", "needs a separator"),
    ] {
        let error = run(&format!(
            "pub fn main() {{ ini::Format::new().{declaration}; Ok(()) }}"
        ))
        .unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn writes_yaml_that_reads_the_same() {
    run(r#"
        pub fn main() {
            let value = #{
                text: ["true", "1", "", "null", "a: b", "a # b", "two\nlines\n", " padded "],
                other: #{ z: true, a: -1, m: 0.5, nothing: () },
                empty: [[], #{}],
            };
            assert_eq!(yaml::from_string(yaml::to_string(value)?)?, value);
            assert_eq!(yaml::from_bytes(yaml::to_bytes(value)?)?, value);
            assert_eq!(yaml::to_string(#{ b: (1, Some(2)), a: None })?, "a: null\nb:\n- 1\n- 2\n");
            Ok(())
        }"#)
    .unwrap();
}

#[test]
fn writes_keys_in_alphabetical_order() {
    run(r#"
        pub fn main() {
            let value = #{ d: 1, b: #{ z: 1, y: [#{ q: 1, p: 2 }] }, c: "x", a: 0.5, e: true };
            assert_eq!(
                json::to_string(value)?,
                "{\"a\":0.5,\"b\":{\"y\":[{\"p\":2,\"q\":1}],\"z\":1},\"c\":\"x\",\"d\":1,\"e\":true}",
            );
            assert_eq!(json::from_bytes(json::to_bytes(value)?)?, value);
            assert_eq!(toml::from_string(toml::to_string(value)?)?, value);
            assert_eq!(toml::from_bytes(toml::to_bytes(value)?)?, value);
            Ok(())
        }"#)
    .unwrap();
}

#[test]
fn keeps_the_dates_of_a_toml_file() {
    run(r#"
        pub fn main() {
            let text = "a = 2024-01-02T03:04:05Z\nb = 2024-01-02T03:04:05.25-07:30\nc = 2024-01-02T03:04:05\nd = 2024-01-02\ne = 03:04:05\nf = [2024-01-02]\n";
            let value = toml::from_string(text)?;
            assert_eq!(toml::to_string(value)?, text);
            assert_eq!(value.d, date::Date::parse("2024-01-02")?);
            assert_eq!(value.c.date(), value.d);
            assert_eq!(value.c.time(), value.e);
            let dates = #{ a: value.a, b: value.b, d: Some(value.d) };
            assert_eq!(
                json::to_string(dates)?,
                "{\"a\":\"2024-01-02T03:04:05Z\",\"b\":\"2024-01-02T03:04:05.25-07:30\",\"d\":\"2024-01-02\"}",
            );
            assert_eq!(yaml::from_string(yaml::to_string(dates)?)?.d, "2024-01-02");
            Ok(())
        }"#)
    .unwrap();
}

#[test]
fn panics_on_a_date_format_that_does_not_fit() {
    for format in ["%H", "%"] {
        let error = run(&format!(
            r#"pub fn main() {{ date::Date::parse("2024-01-02")?.format("{format}"); Ok(()) }}"#
        ))
        .unwrap_err();
        assert!(error.contains("cannot format a date"), "{error}");
    }
}

#[test]
fn includes_templates_relative_to_the_one_that_does() {
    run_in_directory(
        r#"
        let parts = path::join(root, "parts")?;
        directory::create(parts)?;
        files::write(path::join(root, "name.j2")?, "{{ name }} on {{ day }}")?;
        files::write(path::join(parts, "b.j2")?, "{% include '../name.j2' %}")?;
        files::write(path::join(parts, "a.j2")?, "{% include 'b.j2' %}\n")?;
        files::write(path::join(root, ".zshrc.j2")?, "{% include 'parts/a.j2' %}")?;
        let templates = jinja::Templates::new(root)?;
        let data = #{ name: "mars", day: date::Date::parse("2024-01-02")? };
        assert_eq!(templates.render(".zshrc.j2", data)?, "mars on 2024-01-02\n");
        assert!(templates.render("missing.j2", data).is_err());
        "#,
    )
    .unwrap();
}

#[test]
fn panics_on_template_data_that_is_not_an_object() {
    let error = run(r#"pub fn main() { jinja::render("", 1)?; Ok(()) }"#).unwrap_err();
    assert!(error.contains("rendered with an object"), "{error}");
}

#[test]
fn matches_a_struct_that_two_scripts_include() {
    run_in_directory(
        r#"
        let errors = "pub struct UnsupportedUpdate;\n pub struct Broken;";
        files::write(path::join(root, "errors.rn")?, errors)?;
        files::write(
            path::join(root, "step.rn")?,
            "mod errors; pub async fn main(args) { if args.is_empty() { Err(errors::UnsupportedUpdate) } else { Err(errors::Broken) } }",
        )?;
        files::write(
            path::join(root, "update.rn")?,
            "mod errors; pub async fn main(step, args) { match step(args).await { Err(errors::UnsupportedUpdate) => \"unsupported\", Err(errors::Broken) => \"broken\", _ => \"other\" } }",
        )?;
        let step = script::load(path::join(root, "step.rn")?)?.function("main")?;
        let update = script::load(path::join(root, "update.rn")?)?.function("main")?;
        assert_eq!(update(step, []).await, "unsupported");
        assert_eq!(update(step, ["--broken"]).await, "broken");
        "#,
    )
    .unwrap();
}

#[test]
fn gives_an_error_for_a_script_that_cannot_be_used() {
    run_in_directory(
        r#"
        let bad = path::join(root, "bad.rn")?;
        files::write(bad, "pub fn main() { nope }")?;
        let error = match script::load(bad) {
            Err(error) => `${error}`,
            Ok(_) => panic!("it compiled"),
        };
        assert!(regex::Regex::new("bad.rn does not compile: [^$]*nope")?.is_match(error), "{error}");

        files::write(bad, "pub fn other() {}")?;
        assert!(script::load(bad)?.function("main").is_err());
        assert!(script::load("/no/such.rn").is_err());
        "#,
    )
    .unwrap();
}
