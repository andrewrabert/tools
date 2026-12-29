use std::fs;
use std::os::unix::fs::PermissionsExt;

use rhai::{Dynamic, EvalAltResult};

use crate::docs::docs;
use crate::{DOCS, Exit, Purpose, Stopped, engine, modules};

/// What the code ends with, or why it failed.
fn run(code: &str) -> Result<Dynamic, Box<EvalAltResult>> {
    engine(None, Purpose::Running).eval::<Dynamic>(code)
}

fn failure(code: &str) -> String {
    run(code).expect_err("the code fails").to_string()
}

#[test]
fn the_reference_is_what_the_modules_document() {
    snapbox::assert_data_eq!(docs(), snapbox::file!["../docs.md"].raw());
    assert_eq!(docs(), DOCS);
}

#[test]
fn documents_every_module_in_the_names_a_script_uses() {
    let docs = docs();
    for (name, _) in modules() {
        assert!(
            docs.contains(&format!("\n## {name}\n\n")),
            "{name} is missing:\n{docs}"
        );
    }
    for rust in ["&str", "&mut", "Result<", "i64", "EvalAltResult", "///"] {
        assert!(!docs.contains(rust), "{rust} shows:\n{docs}");
    }
    assert!(
        docs.contains("- `Command.cwd(directory: string) -> Command`"),
        "{docs}"
    );
    assert!(docs.contains("- `TempFile.path -> string`"), "{docs}");
    assert!(docs.contains("- `process::CAPTURE`: Output"), "{docs}");
}

#[test]
fn a_group_has_its_members_and_those_it_is_the_primary_group_of() {
    let me = nix::unistd::User::from_uid(nix::unistd::Uid::current())
        .unwrap()
        .unwrap();
    let primary = nix::unistd::Group::from_gid(me.gid).unwrap().unwrap();
    let code = format!(r#"user::group("{}").has_user("{}")"#, primary.name, me.name);
    assert!(run(&code).unwrap().as_bool().unwrap());
    let code = format!(
        r#"user::group("{}").has_user("no-such-user-here")"#,
        primary.name
    );
    assert!(!run(&code).unwrap().as_bool().unwrap());
}

#[test]
fn says_what_failed_and_why() {
    let error = failure(r#"files::read("/nonexistent/file")"#);
    assert!(error.contains("/nonexistent/file"), "{error}");
    let error = failure(r#"process::command("false", []).run()"#);
    assert!(error.contains("false") && error.contains('1'), "{error}");
    let error = failure(r#"process::command("true", []).run().stdout"#);
    assert!(error.contains("stdout"), "{error}");
}

#[test]
fn knows_the_program_that_runs_it() {
    assert_eq!(
        run("env::current_exe()").unwrap().into_string().unwrap(),
        std::env::current_exe().unwrap().to_str().unwrap()
    );
}

#[test]
fn feeds_and_captures_a_program() {
    let code = r#"process::command("cat", []).stdin(" hi ").capture().stdout"#;
    assert_eq!(run(code).unwrap().into_string().unwrap(), " hi ");
    let code = r#"process::command("sh", ["-c", "exit 3"]).allow_failure().run().exit_code"#;
    assert_eq!(run(code).unwrap().as_int().unwrap(), 3);
    let code = r#"process::command("sh", ["-c", "kill -TERM $$"]).allow_failure().run().exit_code"#;
    assert_eq!(run(code).unwrap().as_int().unwrap(), 128 + 15);
}

#[test]
fn exchanges_more_than_a_pipe_holds() {
    let code = r#"
        let text = "";
        text.pad(1_000_000, 'x');
        process::command("cat", []).stdin(text).capture().stdout.len()
    "#;
    assert_eq!(run(code).unwrap().as_int().unwrap(), 1_000_000);
}

#[test]
fn replaces_a_file_but_keeps_its_mode() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("file");
    fs::write(&path, "old").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o751)).unwrap();
    let path = path.to_str().unwrap();
    let _ = run(&format!(r#"files::write_atomic({path:?}, "new")"#)).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "new");
    assert_eq!(
        run(&format!("files::mode({path:?})"))
            .unwrap()
            .as_int()
            .unwrap(),
        0o751
    );
}

#[test]
fn never_deletes_through_a_symlink() {
    let directory = tempfile::tempdir().unwrap();
    let link = directory.path().join("link");
    std::os::unix::fs::symlink(directory.path(), &link).unwrap();
    let error = failure(&format!("directory::delete({:?})", link.to_str().unwrap()));
    assert!(error.contains("not a directory"), "{error}");
    assert!(directory.path().exists());
}

#[test]
fn deletes_what_is_temporary() {
    let code = r"
        let file = temp::file();
        let kept = file.path;
        let dropped = temp::directory().path;
        [path::kind(kept), path::kind(dropped)]
    ";
    let kinds: Vec<Dynamic> = run(code).unwrap().into_array().unwrap();
    assert_eq!(kinds[0].clone().into_string().unwrap(), "file");
    assert!(kinds[1].is_unit());
}

#[test]
fn stops_the_script_on_wrong_arguments() {
    let code = r#"cli::command("tool").arg(cli::arg("name").long("name")).try_get_matches_from(["--nope"])"#;
    let error = run(code).unwrap_err();
    let EvalAltResult::ErrorRuntime(value, _) = error.unwrap_inner() else {
        panic!("{error}");
    };
    assert!(value.is::<Stopped>(), "{value:?}");
}

#[test]
fn reads_arguments_as_declared() {
    let code = r#"
        let matches = cli::command("tool")
            .arg(cli::arg("force").long("force").action(cli::SET_TRUE))
            .arg(cli::arg("names").num_args_min(1))
            .try_get_matches_from(["--force", "a", "b"]);
        [matches.get_flag("force"), matches.get_many("names")]
    "#;
    assert_eq!(format!("{:?}", run(code).unwrap()), r#"[true, ["a", "b"]]"#);
    let error =
        failure(r#"cli::command("tool").arg(cli::arg("x").long("help")).try_get_matches_from([])"#);
    assert!(error.contains("--help"), "{error}");
    let error = failure(r#"cli::command("tool").try_get_matches_from([]).get_one("x")"#);
    assert!(error.contains("declared"), "{error}");
}

#[test]
fn keeps_the_order_of_an_ini_file() {
    let code = r#"
        let format = ini::format().spaces_around_separator(true);
        let file = format.parse("[b]\nz=1\na=2\n[a]\nk=v\n");
        file.set("b", "m", "3");
        file.remove("b", "z");
        format.text(file)
    "#;
    assert_eq!(
        run(code).unwrap().into_string().unwrap(),
        "[b]\na = 2\nm = 3\n[a]\nk = v\n"
    );
    let error = failure(
        r#"let file = ini::format().parse(""); file.set("a", "k", "x\ny"); ini::format().text(file)"#,
    );
    assert!(error.contains('k'), "{error}");
}

#[test]
fn imports_from_the_directory_of_the_started_script() {
    let directory = tempfile::tempdir().unwrap();
    fs::create_dir(directory.path().join("deep")).unwrap();
    fs::write(directory.path().join("name.rhai"), r#"fn get() { "top" }"#).unwrap();
    fs::write(
        directory.path().join("deep/inner.rhai"),
        r#"import "name" as name; fn get() { name::get() }"#,
    )
    .unwrap();
    let started = directory.path().join("main.rhai");
    let ran = engine(Some(&started), Purpose::Running)
        .eval::<String>(r#"import "deep/inner" as inner; inner::get() + " " + script::path()"#)
        .unwrap();
    assert_eq!(ran, format!("top {}", started.display()));
    assert!(failure("script::path()").contains("file"));
}

#[test]
fn exits_from_any_depth_past_every_catch() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("helper.rhai"),
        "fn quit(code) { process::exit(code); }",
    )
    .unwrap();
    let started = directory.path().join("main.rhai");
    for code in [
        "process::exit(3)",
        "fn stop() { process::exit(3) } try { stop(); } catch { 1 }",
        "[1].map(|x| process::exit(3))",
        r#"import "helper" as helper; try { helper::quit(3); } catch { 1 }"#,
    ] {
        let error = engine(Some(&started), Purpose::Running)
            .eval::<Dynamic>(code)
            .unwrap_err();
        let EvalAltResult::ErrorTerminated(exit, _) = error.unwrap_inner() else {
            panic!("{code}: {error}");
        };
        assert_eq!(exit.clone().cast::<Exit>(), Exit(3), "{code}");
    }
    for code in ["process::exit(256)", "process::exit(-1)"] {
        assert!(failure(code).contains("invalid exit code"), "{code}");
    }
}

#[test]
fn writes_and_appends_to_open_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("out.log");
    fs::write(&path, "old").unwrap();
    let path = path.to_str().unwrap();
    let _ = run(&format!(
        r#"
        let replaced = files::open({path:?}, "w");
        replaced.write("hello");
        let same = replaced;
        same.writeln(" world");
        replaced.write(blob(2, 0x21));
        replaced.close();
        const APPENDED = files::open({path:?}, "a");
        APPENDED.write("?");
        "#
    ))
    .unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "hello world\n!!?");
    let error = failure(&format!(
        r#"let file = files::open({path:?}, "a"); let same = file; file.close(); same.write("x")"#
    ));
    assert!(error.contains("is closed"), "{error}");
    let error = failure(&format!("files::open({path:?}, \"r\")"));
    assert!(error.contains("invalid open mode"), "{error}");
}

#[test]
fn has_stdout_and_stderr_everywhere_but_lets_a_script_take_the_names() {
    let _ = run(r#"
        fn report() { stdout.write(""); stderr.write(blob(0)); }
        report();
        [1].for_each(|| stdout.write(""));
    "#)
    .unwrap();
    for code in [
        "let stdout = 1; stdout",
        "fn first(stdout) { stdout } first(1)",
        "let stdout = 1; let read = || stdout; read.call()",
        "let stdout = 1; { let other = 2; stdout }",
    ] {
        assert_eq!(run(code).unwrap().as_int().unwrap(), 1, "{code}");
    }
}

#[test]
fn gathers_the_candidates_of_an_argument_only_for_a_shell() {
    let code = r#"cli::arg("name").value_candidates(|| throw "asked")"#;
    assert!(run(code).is_ok());
    let completing = |code: &str| {
        engine(None, Purpose::Completing)
            .eval::<Dynamic>(code)
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    assert!(completing(code).unwrap_err().contains("asked"));
    assert!(completing(r#"cli::arg("name").value_candidates(|| ["a", "b"])"#).is_ok());
    let error = completing(r#"cli::arg("name").value_candidates(|| [1])"#).unwrap_err();
    assert!(error.contains("not a string"), "{error}");
}
