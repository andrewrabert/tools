use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use crate::{DOCS, Script, Stopped};

/// Runs `code` as a script in `directory`, giving the repr of its last expression.
fn run_in(directory: &Path, code: &str) -> Result<String, Stopped> {
    Script {
        name: "<test>".to_owned(),
        code: code.to_owned(),
        directory: directory.to_owned(),
        arguments: vec!["first".to_owned()],
        rerun: Some(vec!["echo".to_owned(), "script".to_owned()]),
    }
    .run()
    .map(|value| value.py_repr())
}

/// Runs `code` with `root` the path of an empty directory.
fn run(code: &str) -> Result<String, Stopped> {
    let directory = tempfile::tempdir().unwrap();
    run_in(
        directory.path(),
        &format!(
            "import pathlib\nfrom bertbox import *\nroot = pathlib.Path({:?})\n{code}",
            directory.path()
        ),
    )
}

#[test]
fn runs_the_examples_of_the_docs() {
    let mut examples = DOCS.split("```python\n").skip(1).peekable();
    assert!(examples.peek().is_some());
    for example in examples {
        let (code, _) = example.split_once("```").unwrap();
        if let Err(error) = run_in(Path::new("/"), code) {
            panic!("{error}\n{code}");
        }
    }
}

#[test]
fn getuser_prefers_the_environment() {
    let code = "import getpass\nenv.set('LOGNAME', 'someone')\ngetpass.getuser()";
    assert_eq!(run(code).unwrap(), "'someone'");
}

#[test]
fn imports_the_modules_next_to_the_script() {
    let directory = tempfile::tempdir().unwrap();
    let package = directory.path().join("package");
    fs::create_dir(&package).unwrap();
    fs::write(package.join("__init__.py"), "").unwrap();
    fs::write(package.join("other.py"), "ANSWER = 42").unwrap();
    fs::write(
        package.join("module.py"),
        "from package import other\nANSWER = other.ANSWER\nFILE = __file__",
    )
    .unwrap();
    let code = "from package import module\n(module.ANSWER, module.FILE)";
    assert_eq!(
        run_in(directory.path(), code).unwrap(),
        format!("(42, '{}')", package.join("module.py").display())
    );
    let error = run_in(directory.path(), "import missing").unwrap_err();
    assert!(
        error.to_string().contains("No module named 'missing'"),
        "{error}"
    );
}

#[test]
fn follows_absolute_symlinks() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    fs::create_dir(root.join("real")).unwrap();
    fs::write(root.join("real/file"), "contents").unwrap();
    symlink(root.join("real"), root.join("link")).unwrap();
    symlink(root.join("nowhere"), root.join("broken")).unwrap();
    let code = format!(
        "import pathlib
root = pathlib.Path({root:?})
[
    (root / 'link/file').read_text(),
    (root / 'link').is_dir(),
    (root / 'broken').exists(),
    (root / 'broken').is_symlink(),
    (root / 'link/file').resolve() == root / 'real/file',
    (root / 'broken/below').resolve() == root / 'nowhere/below',
    [path.name for path in root.iterdir()],
    [path.name for path in root.glob('link/*')],
    sorted(path.name for path in root.rglob('*')),
]"
    );
    assert_eq!(
        run_in(&root, &code).unwrap(),
        "['contents', True, False, True, True, True, ['broken', 'link', 'real'], ['file'], ['broken', 'file', 'link', 'real']]"
    );
}

#[test]
fn writes_files() {
    assert_eq!(
        run("file = root / 'a/b/file'
file.parent.mkdir(parents=True, exist_ok=True)
file.parent.mkdir(parents=True, exist_ok=True)
file.write_text('text')
files.set_mode(file, 0o600)
files.write_atomic(file, b'bytes')
files.copy(file, root / 'copy')
file.unlink()
file.unlink(missing_ok=True)
((root / 'copy').read_bytes(), files.mode(root / 'copy') == 0o600, file.exists())")
        .unwrap(),
        "(b'bytes', False, False)"
    );
}

#[test]
fn says_what_failed_and_why() {
    for (code, reason) in [
        (
            "(root / 'missing').read_text()",
            "FileNotFoundError: [Errno 2] No such file or directory: '",
        ),
        ("root.mkdir()", "FileExistsError: [Errno 17] File exists: '"),
        (
            "symlink.target(root)",
            "OSError: [Errno 22] Invalid argument: '",
        ),
        ("files.copy(root)", "TypeError: missing field `target`"),
        (
            "files.mode(root, root)",
            "TypeError: takes 1 arguments, not 2",
        ),
        ("files.mode(path=root, nope=1)", "unknown field `nope`"),
        (
            "files.set_mode(root, 0o70000)",
            "ValueError: 70000 is not a file mode",
        ),
        ("env.set('A=B', '')", "ValueError: \"A=B\" cannot name"),
        (
            "await process.run()",
            "ValueError: there is no command to run",
        ),
        (
            "await process.run('no-such-program', 'a b')",
            "FileNotFoundError: [Errno 2] No such file or directory: running no-such-program 'a b'",
        ),
        (
            "await process.run('pwd', cwd=root / 'missing')",
            "/missing'",
        ),
        (
            "await process.run('sh', '-c', 'echo oops >&2; exit 3', stderr=process.CAPTURE)",
            "exited with 3: oops",
        ),
        (
            "cli.parse(cli.command('x', '', [cli.flag('a'), cli.flag('a')]))",
            "the name \"a\" is taken",
        ),
        (
            "cli.parse(cli.command('x', '', [cli.rest('a'), cli.value('b')]))",
            "\"b\" cannot come after \"a\"",
        ),
    ] {
        let error = run(code).expect_err(code).to_string();
        assert!(error.contains(reason), "{code}: {error}");
    }
}

#[test]
fn ends_with_an_exit_code_or_a_message() {
    assert!(matches!(run("raise SystemExit"), Err(Stopped::Exit(0))));
    assert!(matches!(
        run("raise SystemExit('3')"),
        Err(Stopped::Exit(3))
    ));
    assert!(matches!(
        run("raise SystemExit('no')"),
        Err(Stopped::Message(message)) if message == "no"
    ));
    let command = "cli.parse(cli.command('x', 'y'), ";
    assert!(matches!(
        run(&format!("{command}['--help'])")),
        Err(Stopped::Exit(0))
    ));
    assert!(matches!(
        run(&format!("{command}['--nope'])")),
        Err(Stopped::Exit(2))
    ));
}

#[test]
fn runs_finally_before_it_ends() {
    let directory = tempfile::tempdir().unwrap();
    let code = format!(
        "import pathlib\nfrom bertbox import cli
try:
    cli.parse(cli.command('x', 'y'), ['--nope'])
finally:
    pathlib.Path({:?}).write_text('')",
        directory.path().join("ended")
    );
    assert!(matches!(
        run_in(directory.path(), &code),
        Err(Stopped::Exit(2))
    ));
    assert!(directory.path().join("ended").exists());
}

#[test]
fn takes_the_arguments_of_the_script() {
    assert_eq!(
        run("cli.parse(cli.command('x', 'y', [cli.value('name')])).name").unwrap(),
        "'first'"
    );
}

#[test]
fn runs_itself_again() {
    assert_eq!(
        run("(await process.run(*process.this_script(), 'again', stdout=process.CAPTURE)).stdout")
            .unwrap(),
        "'script again\\n'"
    );
}

#[test]
fn passes_the_environment_on() {
    assert_eq!(
        run("import os
env.set('GREETING', 'hello')
shell = await process.run('sh', '-c', 'echo $GREETING $OTHER', env={'OTHER': 'you'}, stdout=process.CAPTURE)
(shell.stdout, os.getenv('GREETING'), os.getenv('NO_SUCH_VARIABLE', 'default'), 'OTHER' in os.environ)")
        .unwrap(),
        "('hello you\\n', 'hello', 'default', False)"
    );
}

#[test]
fn waits_for_what_it_started_in_any_order() {
    assert_eq!(
        run("import asyncio
async def main():
    slow = asyncio.create_task(asyncio.sleep(0.05))
    quick = process.run('true')
    await slow
    return (await quick).exit_code
asyncio.run(main())")
        .unwrap(),
        "0"
    );
}
