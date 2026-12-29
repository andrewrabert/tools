# Modules of rhaix

Besides Rhai's own: https://rhai.rs/book/ref/

A script started from a file imports its modules, such as `import "lib/fs" as fs;`, from the directory that file is in.

A script writes with `stdout.writeln("text")` and `stderr.writeln("text")`.

A script that finishes normally exits 0; one that throws exits 1. To fail with an error message, call `stderr.writeln("text")`, then `process::exit(1)`. Rhai's built-in `exit(value)` instead returns `value` as the script's result and exits 0.

## cli

The command line of a script, as clap takes it: <https://docs.rs/clap/latest/clap/>

For shell completions, define `fn command()` returning a `cli::Command` and use
`command().try_get_matches_from(args)` in `main(args)`. The shell then asks the script itself
what could come next, each time, which runs initialization and `command()`, including their
imports, but not `main()`: keep operational work in `main()`. See `rhaix completions --help`
for shell setup.

- type `Arg`: An argument a command takes.
- type `ArgAction`: What an argument does with what it is given: `SET_TRUE` makes it a flag, true when given;
  `APPEND` gathers each value it is given.
- type `ArgMatches`: The arguments as a command took them.
- type `Command`: What a script, or a subcommand of it, takes.
- type `Stopped`: Why the script is not to go on: its help was asked for, or its arguments are wrong; rhaix
  prints it and exits when the script does not catch it.
- `cli::APPEND`: ArgAction
- `cli::SET_TRUE`: ArgAction
- `cli::arg(id: string) -> Arg`
  An argument that is positional until it is given a long or a short name.
- `cli::command(name: string) -> Command`
- `Arg.action(action: ArgAction) -> Arg`
- `Arg.allow_hyphen_values(allow: bool) -> Arg`
- `Arg.help(help: string) -> Arg`
- `Arg.long(long: string) -> Arg`
- `Arg.num_args(number: int) -> Arg`
  Exactly that many values.
- `Arg.num_args(range: range) -> Arg`
- `Arg.num_args(range: range=) -> Arg`
- `Arg.num_args_min(number: int) -> Arg`
  At least that many values, as Rhai has no range without an end.
- `Arg.required(required: bool) -> Arg`
- `Arg.short(short: char) -> Arg`
- `Arg.trailing_var_arg(trailing: bool) -> Arg`
- `Arg.value_candidates(candidates: FnPtr) -> Arg`
  Completes the value in a shell with the strings the closure returns; any other value is
  still taken. The closure is called only when a shell asks what could come next, and then
  each time, whichever argument is being completed: keep it quick.
- `Arg.value_name(name: string) -> Arg`
- `ArgMatches.get_flag(id: string) -> bool`
  Whether the flag was given.
- `ArgMatches.get_many(id: string) -> any`
  The values, or () when none were given.
- `ArgMatches.get_one(id: string) -> any`
  The value, or () when it was not given.
- `ArgMatches.subcommand() -> any`
  [name, matches] of the subcommand given, or () for none.
- `Command.about(about: string) -> Command`
- `Command.arg(arg: Arg) -> Command`
- `Command.arg_required_else_help(help: bool) -> Command`
- `Command.subcommand(subcommand: Command) -> Command`
- `Command.subcommand_required(required: bool) -> Command`
- `Command.try_get_matches_from(arguments: array) -> ArgMatches`
  The arguments as the command takes them, or else a Stopped thrown for its help or mistake.
- `Stopped.to_debug() -> string`
  The help, or the mistake, as clap prints it.
- `Stopped.to_string() -> string`
  The help, or the mistake, as clap prints it.

## directory

Directories, which a path names.

- `directory::create(path: string)`
  Creates the directory with its parents; fine if it exists.
- `directory::delete(path: string)`
  Deletes the directory and all that is in it; throws for a file or symlink; nothing there
  is already deleted.
- `directory::glob(pattern: string) -> array`
  The paths that match, such as "/etc/*.conf".
- `directory::list(path: string) -> array`
  The paths in the directory, sorted.
- `directory::walk(path: string) -> array`
  Every path under the directory, sorted by name, each directory before what is in it.

## env

Environment variables, which the programs the script runs inherit.

- `env::current_exe() -> string`
  The path of the program that runs the script.
- `env::get(name: string) -> any`
  The value, or () when it is not set.
- `env::read_file(path: string) -> map`
  The variables of a dotenv file, such as /etc/os-release, which are not set.
- `env::remove(name: string)`
- `env::set(name: string, value: string)`

## files

Files, which a path names. CONTENTS is a string or a blob.

- type `File`: An open file handle for writing.
- `files::copy(from: string, to: string)`
- `files::delete(path: string)`
  Deletes a file or symlink; nothing there is already deleted.
- `files::group(path: string) -> string`
  The group's name, or its number when no group has it.
- `files::mode(path: string) -> int`
  The permission bits, such as 0o644.
- `files::open(path: string, mode: string) -> File`
  Opens the file for writing, creating it if needed. MODE is `"w"` to truncate or `"a"` to
  append.
- `files::owner(path: string) -> string`
  The owner's name, or their number when no user has it.
- `files::read(path: string) -> string`
  The file's text.
- `files::read_bytes(path: string) -> blob`
  The file's bytes.
- `files::set_mode(path: string, mode: int)`
- `files::touch(path: string)`
  Creates the file, or updates its modification time.
- `files::write(path: string, contents: any)`
  Writes CONTENTS to the file, in place of what it held.
- `files::write_atomic(path: string, contents: any)`
  Replaces the file with CONTENTS in one step, keeping the mode of the one it replaces.
- `File.close()`
  Closes the file; subsequent writes throw.
- `File.write(contents: any)`
  Writes CONTENTS (a string or blob) without a trailing newline.
- `File.writeln(text: string)`
  Writes the text and a newline.

## host

The machine the script runs on.

- `host::architecture() -> string`
  Such as `x86_64` or `aarch64`.
- `host::name() -> string`
  The hostname.
- `host::os() -> string`
  Such as `linux` or `macos`.

## ini

INI files, in the format a program writes them.

- type `Ini`: The sections of an INI file, with their keys and values.
- type `IniFormat`: How a program writes its INI files.
- `ini::format() -> IniFormat`
  = as the separator, # and ; as comments, case sensitive, no spaces nor blank lines.
- `Ini.get(section: string, key: string) -> any`
  The value, or () when the section has no such key.
- `Ini.keys(section: string) -> array`
  The keys of the section, "" for those above the first header.
- `Ini.remove(section: string, key: string)`
- `Ini.remove_section(section: string)`
- `Ini.sections() -> array`
  The named sections, in the order of the file.
- `Ini.set(section: string, key: string, value: string)`
- `IniFormat.blank_lines_between_sections(lines: int) -> IniFormat`
- `IniFormat.case_sensitive(sensitive: bool) -> IniFormat`
  Whether sections and keys keep their case.
- `IniFormat.comments(symbols: array) -> IniFormat`
  The symbols a comment line starts with.
- `IniFormat.inline_comments(allowed: bool) -> IniFormat`
  Whether a comment can follow a value on its line.
- `IniFormat.parse(text: string) -> Ini`
- `IniFormat.separators(separators: array) -> IniFormat`
  The symbols between a key and its value, of which the first is written.
- `IniFormat.spaces_around_separator(spaces: bool) -> IniFormat`
- `IniFormat.text(ini: Ini) -> string`
  The text of the file; throws when the format cannot write what it holds so it reads back.

## path

Paths, and the user's base directories.

- `path::cache() -> string`
  The XDG cache directory, such as ~/.cache.
- `path::config() -> string`
  The XDG config directory, such as ~/.config.
- `path::data() -> string`
  The XDG data directory, such as ~/.local/share.
- `path::extension(path: string) -> any`
  What follows the last dot of the last part, or ().
- `path::home() -> string`
  The user's home directory.
- `path::join(base: string, rest: string) -> string`
  The base with the rest after it, or the rest itself when it is absolute.
- `path::kind(path: string) -> any`
  What is at the path, without following a symlink there: "file", "directory", "symlink",
  or "special" for a device, socket or pipe; () for nothing.
- `path::name(path: string) -> any`
  The last part of the path, or ().
- `path::parent(path: string) -> any`
  The path without its last part, or ().
- `path::runtime() -> string`
  `XDG_RUNTIME_DIR`; throws if it is not set.

## process

Running external programs and exiting the script.

- type `Command`: A program to run, and how; a program fails the script when it exits with other than 0.
- type `Completed`: A program that has ended.
- type `Output`: Where a program's stdout or stderr goes: `INHERIT`, where the script's own goes; `DISCARD`;
  `CAPTURE`, to the script as text; or `CAPTURE_BYTES`, to the script as a blob.
- `process::CAPTURE`: Output
- `process::CAPTURE_BYTES`: Output
- `process::DISCARD`: Output
- `process::INHERIT`: Output
- `process::command(program: string, arguments: array) -> Command`
  The program, found in PATH unless it has a /, with its arguments.
- `process::exit(code: int)`
  Exits the script immediately from any depth with CODE (0..=255). Prints nothing and
  bypasses `catch`.
- `process::find(program: string) -> any`
  Where PATH has the program, or ().
- `Command.allow_failure() -> Command`
  Completes whatever the program exits with.
- `Command.capture() -> Completed`
  Runs the program with its stdout captured as text.
- `Command.cwd(directory: string) -> Command`
  Runs the program in the directory.
- `Command.env(name: string, value: string) -> Command`
  Runs the program with the variable set.
- `Command.env_remove(name: string) -> Command`
  Runs the program without the variable.
- `Command.run() -> Completed`
  Runs the program and waits for it to end.
- `Command.stderr(output: Output) -> Command`
- `Command.stdin(contents: any) -> Command`
  Feeds CONTENTS, a string or a blob, to the program's stdin.
- `Command.stdout(output: Output) -> Command`
- `Completed.exit_code -> int`
  For a program a signal ended, 128 and the signal's number, as a shell gives.
- `Completed.stderr -> any`
  The captured stderr; throws when it was not captured.
- `Completed.stdout -> any`
  The captured stdout; throws when it was not captured.
- `Completed.stdout_lines() -> array`
  The lines of the stdout captured as text.

## regex

Rust's regular expressions: <https://docs.rs/regex/latest/regex/>

- type `Captures`: What the groups of a regular expression matched.
- type `Regex`: A compiled regular expression.
- `regex::compile(pattern: string) -> Regex`
- `Captures.group(number: int) -> any`
  What the group of that number matched, 0 for the whole match, or () for a group that took
  no part in the match.
- `Captures.named(name: string) -> any`
  What the group of that name matched, or () when it took no part in the match.
- `Regex.captures(text: string) -> any`
  What the groups of the first match matched, or ().
- `Regex.find(text: string) -> any`
  The first match, or ().
- `Regex.find_all(text: string) -> array`
- `Regex.is_match(text: string) -> bool`
- `Regex.replace_all(text: string, replacement: string) -> string`
  The text with each match replaced; $1 or $name in the replacement stands for a group.
- `Regex.split(text: string) -> array`
  The parts of the text between the matches.

## script

The script that was started.

- `script::path() -> string`
  The file of the started script; throws for code from stdin or the command line.

## stream

`stdout` and `stderr` are available in every script and function unless shadowed by a local
variable. Writes are flushed immediately.

- type `Stream`: `stdout` or `stderr`.
- `Stream.write(contents: any)`
  Writes CONTENTS (a string or blob) without a trailing newline.
- `Stream.writeln(text: string)`
  Writes the text and a newline.

## symlink

Symbolic links.

- `symlink::create(path: string, target: string)`
  Creates a symlink at the path that points at the target.
- `symlink::replace(path: string, target: string)`
  Puts the symlink in place of the file or symlink at the path in one step.
- `symlink::resolve(path: string) -> string`
  The absolute path with every symlink followed; throws if nothing is at the end.
- `symlink::target(path: string) -> string`
  What the symlink points at, as written.

## temp

Temporary files and directories, deleted with all in them once the script no longer holds them.

- type `TempDirectory`: An empty directory.
- type `TempFile`: An empty file.
- `temp::directory() -> TempDirectory`
- `temp::file() -> TempFile`
- `TempDirectory.path -> string`
- `TempFile.path -> string`

## terminal

The terminal, whose styling is left out where it would not show.

- type `Color`: A color of the text.
- `terminal::BLACK`: Color
- `terminal::BLUE`: Color
- `terminal::CYAN`: Color
- `terminal::GREEN`: Color
- `terminal::MAGENTA`: Color
- `terminal::RED`: Color
- `terminal::WHITE`: Color
- `terminal::YELLOW`: Color
- `terminal::bold(text: string) -> string`
- `terminal::colored(text: string, color: Color) -> string`
- `terminal::eprintln(text: string)`
  Prints the text and a newline to stderr.
- `terminal::println(text: string)`
  Prints the text and a newline to stdout.
- `terminal::stderr_is_terminal() -> bool`
- `terminal::stdin_is_terminal() -> bool`
- `terminal::stdout_is_terminal() -> bool`
- `terminal::write(text: string)`
  Prints the text to stdout as it is, without a newline after it.

## toml

TOML tables as Rhai maps, with arrays, strings, numbers and booleans.
Comments and formatting are not preserved when writing.

- `toml::parse(text: string) -> any`
  Parse a TOML document. Dates and times become strings; writing them produces quoted strings.
  Example: `let config = toml::parse(files::read("config.toml"));`
- `toml::text(value: any) -> string`
  Serialize a map as TOML. Throws for (), unsupported script types or a non-map root.
  Example: `files::write_atomic("config.toml", toml::text(config));`

## user

Users and groups.

- type `Group`: A group, by its name and number.
- type `User`: A user, by their name and number.
- `user::current() -> User`
  The user the script runs as.
- `user::group(name: string) -> any`
  The group of that name, or ().
- `Group.gid -> int`
- `Group.has_user(user: string) -> bool`
  Whether the user of that name is in the group: the group lists them, or
  it is their primary group. False for a user who does not exist.
- `Group.members -> array`
  The users the group lists, not those whose primary group it is.
- `Group.name -> string`
- `User.name -> string`
- `User.uid -> int`

## uuid

Universally unique identifiers.

- `uuid::random() -> string`
  A version 4 UUID.

## yaml

YAML as Rhai maps, arrays, strings, numbers, booleans and () for null.
Comments, tags, anchors and formatting are not preserved when writing.

- `yaml::parse(text: string) -> any`
  Parse one YAML document. Mapping keys are read as strings; complex keys are unsupported.
  Integers outside Rhai's signed 64-bit range become floats and may lose precision.
  Example: `let config = yaml::parse(files::read("config.yaml"));`
- `yaml::text(value: any) -> string`
  Serialize a value as YAML. Throws for unsupported script types.
  Example: `files::write_atomic("config.yaml", yaml::text(config));`
