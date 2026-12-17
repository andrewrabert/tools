# Python scripts that act on the machine

A script is Python as Monty runs it: no third-party packages, and only part of the language and of
the standard library. Some of the modules it lacks are added, with Python's own API; what they do not
cover is in the `bertbox` module:

    from bertbox import cli, env, files, process, symlink, user

- A path is a str or a `pathlib.Path`. A relative one is from the directory the script was started in.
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
- There is no `yield`, `async with`, `@staticmethod`, `@classmethod`, `@property`, `del`, or class that
  inherits from an exception.
- `raise SystemExit` ends the script. With "3" the exit code is 3; with any other text that is printed
  to stderr and the exit code is 1. The argument has to be a str.

## The standard library that is added

Each has only what is named here, and behaves as in Python 3.14 except where noted.

    asyncio_subprocess      create_subprocess_exec(program, *args, stdin, stdout, stderr, cwd, env), PIPE, DEVNULL
                            asyncio.subprocess, by a name that Monty can import. Its Process has pid,
                            returncode and communicate(input=None); returncode is None until communicate
                            is done.
    configparser            RawConfigParser(): add_section, defaults, get, has_option, has_section, options,
                            optionxform, read_string, remove_section, sections, set, write
                            All its errors are a ValueError.
    getpass                 getpass(prompt="Password: ", stream=None, *, echo_char=None), getuser()
                            Ctrl-D raises an OSError, as Monty has no EOFError.
    grp                     getgrall(), getgrgid(id), getgrnam(name)
    io                      StringIO(initial_value=""): getvalue, write
    multiprocessing         cpu_count()
    platform                system()
    posix                   close(fd), fsync(fd), getuid(), lseek(fd, position, whence), read(fd, length),
                            write(fd, data)
    pwd                     getpwnam(name), getpwuid(uid)
    shlex                   join(split_command), quote(s)
    shutil                  copyfile(src, dst, *, follow_symlinks=True), rmtree(path, ignore_errors=False),
                            which(cmd, mode=os.F_OK | os.X_OK, path=None)
    socket                  gethostname()
    tempfile                mkdtemp(suffix=None, prefix=None, dir=None),
                            mkstemp(suffix=None, prefix=None, dir=None, text=False),
                            NamedTemporaryFile(mode="w+b", *, suffix=None, prefix=None, dir=None, delete=True,
                            delete_on_close=True): close, closed, fileno, flush, mode, name, read,
                            readable, readline, readlines, seek, tell, write
                            posix.fsync takes their fileno(). Go through readlines(), not the file itself.
    uuid                    uuid4()

```python
import asyncio
import os

import asyncio_subprocess


async def main():
    sort = await asyncio_subprocess.create_subprocess_exec(
        "sort",
        "-r",
        stdin=asyncio_subprocess.PIPE,
        stdout=asyncio_subprocess.PIPE,
    )
    stdout, stderr = await sort.communicate(b"a\nb\n")
    assert stdout == b"b\na\n"
    assert stderr is None

    shell = await asyncio_subprocess.create_subprocess_exec(
        "sh",
        "-c",
        'echo "$GREETING from $PWD"; exit 3',
        cwd="/",
        env={**os.environ, "GREETING": "hello"},
        stdout=asyncio_subprocess.PIPE,
    )
    stdout, _ = await shell.communicate()
    assert shell.returncode == 3
    assert stdout == b"hello from /\n"


asyncio.run(main())
```

```python
import grp
import pathlib
import platform
import pwd
import shutil
import tempfile

scratch = pathlib.Path(tempfile.mkdtemp())
file = scratch / "file"
file.write_text("text")
assert shutil.copyfile(file, scratch / "copy") == scratch / "copy"
owner = pwd.getpwuid(file.stat().st_uid)
assert pwd.getpwnam(owner.pw_name) == owner
assert grp.getgrgid(0).gr_gid == 0
shutil.rmtree(scratch)
assert not scratch.exists()
assert shutil.which("sh") is not None
assert platform.system() in ("Linux", "Darwin", "Android")
```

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

args = cli.parse(dotfiles, ["-v", "update", "--skip", "kde", "--skip=uv", "rust", "--force"])
assert args.verbose
assert args.command == "update"
assert args.arguments.skip == ["kde", "uv"]
assert args.arguments.pattern == "rust"
assert args.arguments.args == ["--force"]
assert cli.parse(dotfiles, ["link-bin"]).command == "link-bin"
```

## process

    this_script()
        The command that runs this script file again, as a list for sudo or env to run. It is the
        running bertbox and script, wherever they are.

## files

    set_mode(path, mode)
    touch(path)                                 create it, or set its modification time to now

## symlink

    create(path, target)
    target(path)                                what it says, as a Path, followed or not

```python
import pathlib
import shutil
import stat
import tempfile

from bertbox import files, symlink

scratch = pathlib.Path(tempfile.mkdtemp())
try:
    script = scratch / "hello.sh"
    with tempfile.NamedTemporaryFile("w", dir=scratch, delete=False) as file:
        file.write("#!/bin/sh\necho hello\n")
    pathlib.Path(file.name).rename(script)
    files.set_mode(script, 0o755)
    assert stat.S_IMODE(script.stat().st_mode) == 0o755

    link = scratch / "link"
    symlink.create(link, script)
    assert link.is_symlink()
    assert symlink.target(link) == script
    assert link.resolve() == script.resolve()
    assert [path.name for path in scratch.glob("*.sh")] == ["hello.sh"]
finally:
    shutil.rmtree(scratch)
```

## env

    set(name, value)                            for the script and the programs it runs afterwards

## user

    home()                                      a Path

```python
import os

from bertbox import env, user

env.set("GREETING", "hello")
assert os.environ["GREETING"] == "hello"
assert user.home().is_absolute()
```
