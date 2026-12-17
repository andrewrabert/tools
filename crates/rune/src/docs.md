# Modules for machine scripts

These come on top of Rune's standard library and the `base64`, `fs`, `http`, `rand`, `signal` and
`time` modules of `rune-modules`.

- Paths are strings. A relative path is from the directory the script was started in.
- CONTENTS is a string or bytes.
- What can fail gives a `Result`, whose error prints what failed and why. Functions without
  `Result` below cannot fail.

## cli

The part of Rust's clap that scripts use, under the same names: https://docs.rs/clap/latest/clap/

    Command::new(name) -> Command
    Command.about(text)
    Command.arg(Arg)
    Command.subcommand(Command)
    Command.subcommand_required(bool)
    Command.arg_required_else_help(bool)
        Each gives the command back, so they chain.
    Command.try_get_matches_from(arguments) -> Result<ArgMatches>
        Takes what main(args) was given, which has no program name in front. Pass the error on with
        `?`: the script then ends by printing its help and exiting 0 for --help, or by printing the
        mistake and exiting 2.

    Arg::new(id) -> Arg                         by position, unless it has a long or short
    Arg.long(name)                              --name
    Arg.short(CHARACTER)                        -n
    Arg.help(text)
    Arg.value_name(text)                        what the help calls the value
    Arg.required(bool)
    Arg.action(ArgAction)
        ArgAction::SetTrue                      a flag, which takes no value
        ArgAction::Append                       can be given any number of times
    Arg.num_args(NUMBER or RANGE)               such as 2 or 0..
    Arg.trailing_var_arg(bool)                  all that is left, for the last one by position
    Arg.allow_hyphen_values(bool)               values can start with a hyphen
        Each gives the argument back, so they chain.

    ArgMatches.get_flag(id) -> bool
    ArgMatches.get_one(id) -> Option<String>
    ArgMatches.get_many(id) -> Option<Vec<String>>
        None if it was not given.
    ArgMatches.subcommand() -> Option<(name, ArgMatches)>

A mistake in what is declared panics, and so does reading an argument that is not declared.

```rune
use cli::{Arg, ArgAction, Command};

pub fn main() {
    let command = Command::new("dotfiles")
        .about("Set up this machine")
        .subcommand_required(true)
        .arg(Arg::new("verbose").long("verbose").short('v').help("Say more").action(ArgAction::SetTrue))
        .subcommand(Command::new("update")
            .about("Run the update steps")
            .arg(Arg::new("skip").long("skip").short('s').value_name("REGEX").action(ArgAction::Append))
            .arg(Arg::new("pattern").value_name("PATTERN").help("Only run the steps that match"))
            .arg(Arg::new("args").num_args(0..).trailing_var_arg(true).allow_hyphen_values(true)))
        .subcommand(Command::new("link-bin").about("Link the commands"));

    let arguments = ["-v", "update", "-s", "kde", "--skip=uv", "rust", "--force"];
    let matches = command.try_get_matches_from(arguments)?;
    assert!(matches.get_flag("verbose"));
    let (name, update) = matches.subcommand().unwrap();
    assert_eq!(name, "update");
    assert_eq!(update.get_many("skip"), Some(["kde", "uv"]));
    assert_eq!(update.get_one("pattern"), Some("rust"));
    assert_eq!(update.get_many("args"), Some(["--force"]));
    Ok(())
}
```

## date

    Zoned                                       a date, time and offset: 2024-01-02T03:04:05+01:00
    DateTime                                    a date and time: 2024-01-02T03:04:05
    Date                                        2024-01-02
    Time                                        03:04:05
        Each prints as shown, and compares with its own type.
    Each::parse(text) -> Result<Each>
    Each.format(format) -> String
        The format is as for strftime: https://docs.rs/jiff/latest/jiff/fmt/strtime/
        Panics if it is wrong, or asks for what the type does not have.

    Zoned::now() -> Zoned                       in the system's time zone
    Zoned::from_timestamp(seconds) -> Result<Zoned>
    Zoned.timestamp() -> int                    seconds since 1970
    Zoned.date() -> Date, Zoned.time() -> Time
    Zoned.add_days(count) -> Result<Zoned>      the same time of day; a negative count goes back
    Zoned.add_seconds(count) -> Result<Zoned>
    Zoned.seconds_until(Zoned) -> int           negative if it is earlier
    DateTime.date() -> Date, DateTime.time() -> Time
    Date.year, Date.month, Date.day
    Date.add_days(count) -> Result<Date>
    Date.days_until(Date) -> int
    Time.hour, Time.minute, Time.second

```rune
use date::{Date, Zoned};

pub fn main() {
    let released = Date::parse("2024-01-31")?;
    let due = released.add_days(30)?;
    assert_eq!(due, Date::parse("2024-03-01")?);
    assert_eq!(released.days_until(due), 30);
    assert_eq!(due.format("%A %-d %B"), "Friday 1 March");
    assert!(Zoned::now().date() > due);

    let backup = Zoned::parse("2024-01-02T03:04:05+01:00")?;
    assert_eq!(`${backup}`, "2024-01-02T03:04:05+01:00");
    assert_eq!(backup.time().hour, 3);
    assert_eq!(backup.seconds_until(Zoned::parse("2024-01-02T03:04:05Z")?), 3600);

    let settings = toml::from_string("released = 2024-01-31")?;
    settings.released = due;
    assert_eq!(toml::to_string(settings)?, "released = 2024-03-01\n");
    Ok(())
}
```

## process

    Command::new(program, [argument, ...]) -> Result<Command>
        A program and its arguments, as strings. No shell is involved.
    Command.cwd(directory)         run in another directory
    Command.env(name, value)       set a variable, on top of the script's environment
    Command.env_remove(name)       leave a variable out
    Command.stdin(CONTENTS)        what the program reads; without it, the script's stdin
    Command.stdout(Output)         where stdout goes
    Command.stderr(Output)         where stderr goes
    Command.allow_failure()        a nonzero exit code is not an error
        Each gives the command back, so they chain.
    Command.run().await -> Result<Completed>
        Run to the end. A nonzero exit code is an error, unless failure is allowed.
    Command.capture().await -> Result<Completed>
        The same as .stdout(Output::Capture).run()

    Output::Inherit                the script's own, which is the default
    Output::Discard                nowhere
    Output::Capture                to the script, as a string; output that is not UTF-8 is an error
    Output::CaptureBytes           to the script, as bytes

    Completed.exit_code            128 plus the signal's number for a program a signal ended
    Completed.stdout               what was captured; panics if nothing was
    Completed.stderr
    Completed.stdout_lines()       the lines of a stdout captured as a string

    find(program) -> Result<Option<String>>
        The path of a program on PATH.

A program the script stops waiting for is killed.

```rune
use process::{Command, Output};

pub async fn main() {
    let sorted = Command::new("sort", ["-r"])?.stdin("a\nb\n").capture().await?;
    assert_eq!(sorted.stdout_lines(), ["b", "a"]);

    let script = "echo $GREETING from $PWD; echo oops >&2; exit 3";
    let shell = Command::new("sh", ["-c", script])?
        .cwd("/")
        .env("GREETING", "hello")
        .stdout(Output::Capture)
        .stderr(Output::Capture)
        .allow_failure()
        .run()
        .await?;
    assert_eq!(shell.exit_code, 3);
    assert_eq!(shell.stdout, "hello from /\n");
    assert_eq!(shell.stderr, "oops\n");

    // Side by side.
    let (first, second) = std::future::join((
        Command::new("echo", ["1"])?.capture(),
        Command::new("echo", ["2"])?.capture(),
    )).await;
    assert_eq!(first?.stdout + second?.stdout, "1\n2\n");
    assert!(process::find("sh")?.is_some());
    Ok(())
}
```

## files

    read(path) -> Result<String>
    read_bytes(path) -> Result<Bytes>
    write(path, CONTENTS) -> Result<()>
    write_atomic(path, CONTENTS) -> Result<()>
        Replace the file in one step, so it is never seen half written. It keeps its mode. A symlink
        is itself replaced.
    copy(from, to) -> Result<()>                contents and mode
    touch(path) -> Result<()>                   create it, or set its modification time to now
    delete(path) -> Result<()>                  a file or symlink; nothing there is fine
    mode(path) -> Result<int>                   such as 0o644
    set_mode(path, mode) -> Result<()>
    owner(path) -> Result<String>               the user's name, or number if it has none
    group(path) -> Result<String>               the group's name, or number if it has none

```rune
pub fn main() {
    let directory = temp::Directory::new()?;
    let script = path::join(directory.path, "hello.sh")?;
    files::write_atomic(script, "#!/bin/sh\necho hello\n")?;
    files::set_mode(script, 0o755)?;
    assert_eq!(files::mode(script)?, 0o755);
    assert_eq!(files::owner(script)?, user::current()?.name);
    files::delete(script)?;
    assert!(path::kind(script)?.is_none());
    Ok(())
}
```

## symlink

    create(path, target) -> Result<()>          an error if something is at path
    replace(path, target) -> Result<()>         in place of a file or symlink, but not a directory
    target(path) -> Result<String>              what the symlink says, followed or not
    resolve(path) -> Result<String>             the absolute path with every symlink followed

```rune
pub fn main() {
    let directory = temp::Directory::new()?;
    let link = path::join(directory.path, "link")?;
    symlink::create(link, "/nowhere")?;
    symlink::replace(link, "/")?;
    assert_eq!(symlink::target(link)?, "/");
    assert_eq!(symlink::resolve(link)?, "/");
    Ok(())
}
```

## directory

    create(path) -> Result<()>                  and its parents; one already there is fine
    list(path) -> Result<Vec<String>>           the paths directly in it, sorted
    walk(path) -> Result<Vec<String>>           every path beneath it; symlinks are not followed
    glob(pattern) -> Result<Vec<String>>        the paths matching *, ?, [a-z] and **, sorted
    delete(path) -> Result<()>                  and all that is in it; nothing there is fine

```rune
pub fn main() {
    let root = temp::Directory::new()?;
    let nested = path::join(root.path, "a/b")?;
    directory::create(nested)?;
    files::write(path::join(nested, "c.txt")?, "c")?;
    assert_eq!(directory::list(root.path)?.len(), 1);
    assert_eq!(directory::walk(root.path)?.len(), 3);
    assert_eq!(directory::glob(path::join(root.path, "**/*.txt")?)?.len(), 1);
    directory::delete(path::join(root.path, "a")?)?;
    assert_eq!(directory::list(root.path)?, []);
    Ok(())
}
```

## temp

    File::new() -> Result<File>                 an empty file
    Directory::new() -> Result<Directory>       an empty directory
    File.path, Directory.path

Each is deleted once the script no longer holds it, so keep it in a variable for as long as its path
is in use.

```rune
pub fn main() {
    let scratch = temp::File::new()?;
    files::write(scratch.path, "notes")?;
    assert_eq!(files::read(scratch.path)?, "notes");
    Ok(())
}
```

## path

    join(base, rest) -> Result<String>          rest alone, if it is absolute
    parent(path) -> Result<Option<String>>
    name(path) -> Result<Option<String>>        its last part
    extension(path) -> Result<Option<String>>   without the dot
    kind(path) -> Result<Option<Kind>>
        Kind::File, Kind::Directory, Kind::Symlink, or Kind::Special for a device, socket or pipe.
        None if nothing is there. A symlink is not followed.
    home() -> Result<String>
    cache(), config(), data() -> Result<String>
        The XDG base directories, such as ~/.config
    runtime() -> Result<String>                 an error if XDG_RUNTIME_DIR is not set

```rune
use path::Kind;

pub fn main() {
    let settings = path::join("/etc", "app/settings.toml")?;
    assert_eq!(path::parent(settings)?, Some("/etc/app"));
    assert_eq!(path::name(settings)?, Some("settings.toml"));
    assert_eq!(path::extension(settings)?, Some("toml"));
    let what = match path::kind("/")? {
        Some(Kind::Directory) => "directory",
        Some(_) => "something else",
        None => "nothing",
    };
    assert_eq!(what, "directory");
    Ok(())
}
```

## hash

    sha256(CONTENTS) -> String                  lowercase hexadecimal
    sha256_file(path) -> Result<String>         the same, without holding the file in memory

```rune
pub fn main() {
    let scratch = temp::File::new()?;
    files::write(scratch.path, "abc")?;
    assert!(hash::sha256("abc").starts_with("ba7816bf"));
    assert_eq!(hash::sha256(b"abc"), hash::sha256_file(scratch.path)?);
    Ok(())
}
```

## env

    get(name) -> Result<Option<String>>
    set(name, value) -> Result<()>
    remove(name) -> Result<()>
    read_file(path) -> Result<object>
        The variables of an env file such as .env, by name, without setting them. $NAME in a value is
        that variable of the environment, or else one from above it in the file.

Changes are seen by the script and the programs it runs afterwards.

```rune
pub fn main() {
    env::set("RUNE_DOCS_EXAMPLE", "1")?;
    assert_eq!(env::get("RUNE_DOCS_EXAMPLE")?, Some("1"));
    env::remove("RUNE_DOCS_EXAMPLE")?;
    assert_eq!(env::get("RUNE_DOCS_EXAMPLE")?, None);

    let scratch = temp::File::new()?;
    files::write(scratch.path, "# Server\nHOST=mars\nexport GREETING='hello there'\n")?;
    let settings = env::read_file(scratch.path)?;
    assert_eq!(settings, #{ HOST: "mars", GREETING: "hello there" });
    Ok(())
}
```

## regex

    Regex::new(pattern) -> Result<Regex>
        The syntax is at https://docs.rs/regex/latest/regex/#syntax. It matches anywhere in the text,
        unless the pattern has ^ and $.
    Regex.is_match(text) -> bool
    Regex.find(text) -> Option<String>          the first match
    Regex.find_all(text) -> Vec<String>         every match
    Regex.captures(text) -> Option<Captures>    the groups of the first match
    Regex.replace_all(text, replacement) -> String
        $1 or ${name} in the replacement is what that group matched, and $$ is a $.
    Regex.split(text) -> Vec<String>            what is between the matches

    Captures.group(number) -> Option<String>    0 is the whole match
    Captures.named(name) -> Option<String>      of a group written (?<name>...)
        None if the group took no part in the match; panics if the regex has no such group.

In a Rune string a backslash is written twice.

```rune
use regex::Regex;

pub fn main() {
    let step = Regex::new("kde.*settings")?;
    assert!(step.is_match("dotfiles/kde/settings"));
    assert!(!step.is_match("dotfiles/uv"));

    let version = Regex::new("(?<major>\\d+)\\.(\\d+)(-rc)?")?;
    let found = version.captures("linux 6.12")?;
    assert_eq!(found.named("major"), Some("6"));
    assert_eq!(found.group(2), Some("12"));
    assert_eq!(found.group(3), None);
    assert_eq!(version.find("linux 6.12"), Some("6.12"));
    assert_eq!(version.find_all("6.12 and 5.4"), ["6.12", "5.4"]);
    assert_eq!(version.replace_all("6.12", "$2.$major"), "12.6");
    assert_eq!(Regex::new(", *")?.split("a,b,  c"), ["a", "b", "c"]);
    Ok(())
}
```

## ini

    Format::new() -> Format
        How a program writes its INI files. Each of these gives the format back, so they chain.
    Format.separators([CHARACTER, ...])         between key and value, "=" and ":" by default; the
                                                first is the one written
    Format.comments([CHARACTER, ...])           what starts a comment, "#" and ";" by default
    Format.inline_comments(bool)                whether one can follow a value; true by default
    Format.case_sensitive(bool)                 true by default; if not, names become lowercase
    Format.spaces_around_separator(bool)        false by default
    Format.blank_lines_between_sections(count)  0 by default

    Format.parse(text) -> Result<Ini>
        A repeated section is joined to the first, and the last of a repeated key counts.
    Format.text(Ini) -> Result<String>
        Sections and keys are in the order they were read, then added. Comments are lost. What would
        not read back the same is an error, such as a value of two lines.

    Ini.sections() -> Vec<String>
    Ini.keys(section) -> Vec<String>            empty if there is no such section
    Ini.get(section, key) -> Option<String>     None too for a key without a separator
    Ini.set(section, key, value)                adds the section and key if they are missing
    Ini.remove(section, key)                    one that is not there is fine
    Ini.remove_section(section)
        The section "" is the keys above the first header, which sections() leaves out.

```rune
use ini::Format;

pub fn main() {
    let kde = Format::new()
        .separators(["="])
        .comments(["#"])
        .inline_comments(false)
        .blank_lines_between_sections(1);

    let rules = kde.parse("[General]\ncount=1\n[Rule][One]\nwmclass=firefox\ncolor=#1e1e2e\n")?;
    assert_eq!(rules.sections(), ["General", "Rule][One"]);
    assert_eq!(rules.get("Rule][One", "color"), Some("#1e1e2e"));
    assert_eq!(rules.get("General", "Count"), None);

    rules.set("General", "count", "2");
    rules.remove("Rule][One", "color");
    assert_eq!(kde.text(rules)?, "[General]\ncount=2\n\n[Rule][One]\nwmclass=firefox\n");
    Ok(())
}
```

## jinja

    render(template, object) -> Result<String>
        A template given as a string, with the object's keys as its variables.
    Templates::new(directory) -> Result<Templates>
    Templates.render(name, object) -> Result<String>
        A template file of the directory.

The syntax is at https://docs.rs/minijinja/latest/minijinja/syntax/. It renders as bertbox's minijinja
tool does:

- A variable that is not there is an error.
- Nothing is escaped for HTML, and the newline at the end of a template is kept.
- What a template includes, imports or extends is relative to that template; for one given as a
  string, to the directory the script was started in.
- Strings, lists and dictionaries have Python's methods. ENV holds the environment variables, and
  now() is the time.

```rune
pub fn main() {
    let host = #{ name: "mars", roles: ["desktop", "nas"] };
    assert_eq!(jinja::render("{{ name }}: {{ roles | join(', ') }}", host)?, "mars: desktop, nas");

    let directory = temp::Directory::new()?;
    files::write(path::join(directory.path, "base.j2")?, "# {{ name }}\n{% block body %}{% endblock %}")?;
    files::write(
        path::join(directory.path, "host.j2")?,
        "{% extends 'base.j2' %}{% block body %}{% for role in roles %}role={{ role }}\n{% endfor %}{% endblock %}",
    )?;
    let templates = jinja::Templates::new(directory.path)?;
    assert_eq!(templates.render("host.j2", host)?, "# mars\nrole=desktop\nrole=nas\n");
    Ok(())
}
```

## json

    from_string(text) -> Result<value>
    from_bytes(bytes) -> Result<value>
        An object is an object, an array a vector, and null is ().
    to_string(value) -> Result<String>
    to_bytes(value) -> Result<Bytes>
    to_string_pretty(value) -> Result<String>
        Keys are in alphabetical order. The pretty one is indented by two spaces, the others are on
        one line, and none ends in a newline. A date is written as a string.

```rune
pub fn main() {
    let host = json::from_string("{\"name\": \"mars\", \"cores\": 8}")?;
    host.cores = 16;
    assert_eq!(json::to_string(host)?, "{\"cores\":16,\"name\":\"mars\"}");
    assert_eq!(json::to_string_pretty(host)?, "{\n  \"cores\": 16,\n  \"name\": \"mars\"\n}");
    Ok(())
}
```

## toml

    from_string(text) -> Result<value>
    from_bytes(bytes) -> Result<value>
        A table is an object, an array a vector. A date or time is one of the types of `date`.
    to_string(value) -> Result<String>
    to_bytes(value) -> Result<Bytes>
        Keys are in alphabetical order. Comments are lost.

```rune
pub fn main() {
    let settings = toml::from_string("[ui]\ntheme = 'dark'\n[editor]\ntabs = 4 # wide\n")?;
    settings.editor.tabs = 2;
    assert_eq!(toml::to_string(settings)?, "[editor]\ntabs = 2\n\n[ui]\ntheme = \"dark\"\n");
    Ok(())
}
```

## script

    path() -> Result<String>
        The full path of the script that was started with `runex FILE`, also in a script it loads.
    load(path) -> Result<Script>
        Compiles another script, without running anything of it. Its `mod` files are looked up from
        where it is.
    load_with_modules(path, directory) -> Result<Script>
        The same, but a `mod` file that is not there is looked up in the directory instead, so the
        script can use modules of the one that loads it.
    Script.function(name) -> Result<Function>
        A public function of it, called like any other: an async one gives a future to await.

Pass it strings, numbers, vectors, objects and the types of these modules. A struct of one script has
no methods in another, but matches a struct that the other has of the same name, in a `mod` of the
same name. A panic in a loaded script ends the script that called it too.

```rune
pub async fn main() {
    let directory = temp::Directory::new()?;
    let path = path::join(directory.path, "greet.rn")?;
    files::write(path, "pub async fn main(name) { Ok(`hello ${name}`) }")?;

    let greet = script::load(path)?.function("main")?;
    assert_eq!(greet("mars").await?, "hello mars");
    Ok(())
}
```

## yaml

    from_string(text) -> Result<value>
    from_bytes(bytes) -> Result<value>
        A mapping is an object, a sequence a vector, and null is (). One document only.
    to_string(value) -> Result<String>
    to_bytes(value) -> Result<Bytes>
        Keys are in alphabetical order, as an object does not keep the one they had. Comments are lost.
        A date is written as a string, and read as one.

```rune
pub fn main() {
    let host = yaml::from_string("name: mars\nroles: [desktop, nas] # both\nscale: 1.5\n")?;
    assert_eq!(host.name, "mars");
    assert_eq!(host.roles, ["desktop", "nas"]);

    host.cores = 16;
    assert_eq!(
        yaml::to_string(host)?,
        "cores: 16\nname: mars\nroles:\n- desktop\n- nas\nscale: 1.5\n",
    );
    Ok(())
}
```

## uuid

    random() -> String                          a version 4 UUID, in lowercase with hyphens

```rune
pub fn main() {
    assert_eq!(uuid::random().len(), 36);
    assert!(uuid::random() != uuid::random());
    Ok(())
}
```

## host

    name() -> Result<String>                    the hostname
    os() -> String                              such as linux, macos or android
    architecture() -> String                    such as x86_64 or aarch64

```rune
pub fn main() {
    assert!(!host::name()?.is_empty());
    assert!(["linux", "macos", "android"].iter().any(|os| os == host::os()));
    assert!(!host::architecture().is_empty());
    Ok(())
}
```

## user

    current() -> Result<User>
    User.name, User.uid
    User.groups() -> Result<Vec<String>>        the names of the groups the user is in
    group(name) -> Result<Option<Group>>
    Group.name, Group.gid
    Group.members                               the names of the users the group lists, which leaves
                                                out those it is only the primary group of

```rune
pub fn main() {
    let me = user::current()?;
    let groups = me.groups()?;
    assert!(!groups.is_empty());
    assert!(user::group("no such group")?.is_none());
    Ok(())
}
```

## terminal

    colored(text, Color) -> String
        Color::Black, Red, Green, Yellow, Blue, Magenta, Cyan or White
    bold(text) -> String
    println(text) -> Result<()>                 to stdout
    eprintln(text) -> Result<()>                to stderr
        Both drop the styling if the stream is not a terminal, or NO_COLOR is set. The println! macro
        always keeps it.
    stdin_is_terminal(), stdout_is_terminal(), stderr_is_terminal() -> bool

```rune
use terminal::Color;

pub fn main() {
    let warning = terminal::bold(terminal::colored("careful", Color::Yellow));
    terminal::eprintln(warning)?;
    Ok(())
}
```
