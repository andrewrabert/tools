# Python scripts that act on the machine

A script is Python as Monty runs it: no third-party packages, and only part of the language and of
the standard library. What it lacks for working with files, programs and the command line is in the
`bertbox` module:

    from bertbox import cli, directory, env, files, host, process, symlink, user

- A path is a str or a `pathlib.Path`. A relative one is from the directory the script was started in.
- CONTENTS is a str or bytes.
- What fails raises an `OSError`, such as `FileNotFoundError`, unless it was asked for wrongly, which
  is a `ValueError` or `TypeError`.

## What Monty has and lacks

- `pathlib`, `os` and `os.path` read and write the real files, except for `open()`: use `read_text`,
  `read_bytes`, `write_text` and `write_bytes`. `Path` has no `home`, `parents`,
  `relative_to`, `symlink_to`, `readlink`, `chmod` or `touch`; the modules below do the last four.
- A `Path` cannot be compared with `<`, so not sorted either. A directory is listed
  by name already.
- `os.environ` is a copy. Change a variable with `env.set`.
- `import` finds modules next to the script, and packages that have an `__init__.py`. Their `__file__` is right; that of the
  script itself is not.
- `getpass` is Python's: `getpass(prompt="Password: ", stream=None, *, echo_char=None)` and `getuser()`.
  `getpass` raises an `OSError` on Ctrl-D, as there is no `EOFError`, and without a terminal, where
  Python's would read stdin.
- There is no `yield`, `async with`, `@staticmethod`, `@classmethod`, `@property`, `del`, or class that
  inherits from an exception.
- `raise SystemExit` ends the script. With "3" the exit code is 3; with any other text that is printed
  to stderr and the exit code is 1. The argument has to be a str.

## cli

    command(name, about, parameters=[], commands=[])
        With commands, one of them has to be given.
    flag(name, help=None, short=None)
    option(name, help=None, short=None, metavar=None, repeated=False)
    value(name, help=None, required=True)       by position
    rest(name, help=None)                       all that is left, options included
        The name is what the script calls it, such as dry_run, which is --dry-run for a flag or option.
    parse(command, arguments=None)
        Reads the arguments, by default those of the script. The result has each parameter by name: a
        flag is a bool, an option or value is a str or None, and a repeated option or the rest is a list.
        With commands it also has `command`, the name of the one given, and `arguments`, its own result.
        For --help this prints the help and raises SystemExit; for a mistake it prints that, and the exit
        code is 2.

```python
from bertbox import cli

dotfiles = cli.command(
    "dotfiles",
    "Set up this machine",
    parameters=[cli.flag("verbose", "Say more", short="v")],
    commands=[
        cli.command(
            "update",
            "Run the updates",
            parameters=[
                cli.option("skip", metavar="PATTERN", repeated=True),
                cli.value("pattern", "Only run the updates that match", required=False),
                cli.rest("args"),
            ],
        ),
        cli.command("link-bin", "Link the commands"),
    ],
)

given = cli.parse(dotfiles, ["-v", "update", "--skip", "kde", "--skip=uv", "rust", "--force"])
assert given.verbose
assert given.command == "update"
assert given.arguments.skip == ["kde", "uv"]
assert given.arguments.pattern == "rust"
assert given.arguments.args == ["--force"]
assert cli.parse(dotfiles, ["link-bin"]).command == "link-bin"
```

## process

    await run(program, *arguments, check=True, cwd=None, env=None, stdin=None, stdout=None, stderr=None)
        Run a program to its end. No shell is involved.
        check       whether a nonzero exit code raises OSError
        cwd         the directory to run it in
        env         variables to set on top of the script's
        stdin       CONTENTS for the program to read; without it, the script's stdin
        stdout, stderr
            CAPTURE         to the script, as a str
            CAPTURE_BYTES   to the script, as bytes
            DISCARD         nowhere
            None            the script's own
        The result has exit_code, stdout and stderr, the latter two None unless captured. A program that
        a signal ended has 128 plus the signal's number for its exit code.
    find(program)                               its path on PATH, or None
    this_script()
        The command that runs this script file again, as a list for sudo or env to run. It is the
        running bertbox and script, wherever they are:
            await process.run("sudo", *process.this_script(), "--as-root")

```python
import asyncio

from bertbox import process


async def main():
    sorted_lines = await process.run("sort", "-r", stdin="a\nb\n", stdout=process.CAPTURE)
    assert sorted_lines.stdout.splitlines() == ["b", "a"]

    shell = await process.run(
        "sh",
        "-c",
        'echo "$GREETING from $PWD"; exit 3',
        cwd="/",
        env={"GREETING": "hello"},
        check=False,
        stdout=process.CAPTURE,
    )
    assert shell.exit_code == 3
    assert shell.stdout == "hello from /\n"
    assert shell.stderr is None

    # Side by side.
    first, second = await asyncio.gather(
        process.run("echo", "1", stdout=process.CAPTURE),
        process.run("echo", "2", stdout=process.CAPTURE_BYTES),
    )
    assert (first.stdout, second.stdout) == ("1\n", b"2\n")

    try:
        await process.run("false")
    except OSError as error:
        assert str(error) == "false exited with 1"


asyncio.run(main())
assert process.find("sh") is not None
assert process.find("no-such-program") is None
```

## files

    copy(source, target)                        the contents, not the mode
    group(path), owner(path)                    the name, or the number if it has none
    mode(path)                                  such as 0o644
    set_mode(path, mode)
    touch(path)                                 create it, or set its modification time to now
    write_atomic(path, CONTENTS)
        Replace the file in one step, so it is never seen half written. It keeps its mode. A symlink is
        itself replaced.

## directory

    delete(path)                                and all that is in it; nothing there is fine
    temporary()                                 the Path of a new one, which the script is to delete

## symlink

    create(path, target)
    target(path)                                what it says, as a Path, followed or not

```python
from bertbox import directory, files, symlink, user

scratch = directory.temporary()
try:
    script = scratch / "hello.sh"
    files.write_atomic(script, "#!/bin/sh\necho hello\n")
    files.set_mode(script, 0o755)
    assert files.mode(script) == 0o755
    assert files.owner(script) == user.name()

    link = scratch / "link"
    symlink.create(link, script)
    assert link.is_symlink()
    assert symlink.target(link) == script
    assert link.resolve() == script.resolve()
    assert [path.name for path in scratch.glob("*.sh")] == ["hello.sh"]
finally:
    directory.delete(scratch)
assert not scratch.exists()
```

## env

    set(name, value)                            for the script and the programs it runs afterwards

## host

    cpus()                                      how many threads can run at once
    name()                                      the hostname
    os()                                        such as "linux" or "macos"

## user

    id()                                        the number
    name()
    home()                                      a Path
    groups(name)                                the set of groups a user is in, by name

```python
import os

from bertbox import env, host, user

env.set("GREETING", "hello")
assert os.environ["GREETING"] == "hello"
assert host.os() in ("linux", "macos", "android")
assert len(user.groups(user.name())) > 0
assert user.home().is_absolute()
```
