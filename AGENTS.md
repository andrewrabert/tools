# AGENTS.md

## What this is

bertbox is a multicall binary (busybox-style) of personal command-line tools.
A tool runs as `bertbox <tool>`, `bertbox-<tool>`, or `<tool>`.
Code that runs bertbox executes `dispatch::program()` with `BERTBOX_AS_BERTBOX=1` in the environment and the tool name as the first argument.

## Development

Use or create `just` (`justfile`) recipes for _any_ repeatable development task.

Before commiting changes, ensure the `fmt`, `clippy`, `test`, and `build` recipes all pass.

### Organization
The repository is a virtual Cargo workspace; every crate lives under `crates/<name>/` as package `bertbox-<name>`.
- `crates/bertbox/` the bertbox binary (package `bertbox`)

Library crates for external services, free of CLI concerns (no clap, terminal output, or anyhow).
- `crates/http/` HTTP plumbing shared by bertbox and the API clients
- `crates/forgejo/` Forgejo API client
- `crates/immich/` Immich API client
- `crates/jdownloader/` JDownloader API client
- `crates/redump/` redump.org datfile client

What Rhai scripts can use, command-line parsing with clap and terminal output included.
- `crates/rhai/` modules for files, processes, users, the terminal and the command line, whose reference `docs()` makes from their doc comments

What Rune scripts can use, command-line parsing with clap and terminal output included.
- `crates/rune/` modules for files, processes, users, the terminal and the command line, documented in `src/docs.md`

What Python scripts can use in Monty, command-line parsing with clap and terminal output included.
- `crates/monty/` the standard library modules that Monty lacks, and the `bertbox` module for the command line and what Python has no module for, documented in `src/docs.md`

Starts the binary and dispatches to a tool.
- `crates/bertbox/src/main.rs` entry point & tool registry
- `crates/bertbox/src/dispatch.rs` running bertbox
- `crates/bertbox/src/env_file.rs` global repeatable `--env-file` flag

One module per tool.
- `crates/bertbox/src/tools/` tools
- `crates/bertbox/src/tools/external/` tools from upstream crates

Helpers that many tools share.
- `crates/bertbox/src/atomic_write.rs` atomic file writes
- `crates/bertbox/src/chardet.rs` character encoding detection & decoding
- `crates/bertbox/src/dirs.rs` user base directories (home, cache, config, runtime)
- `crates/bertbox/src/input.rs` input from stdin, args, or clipboard
- `crates/bertbox/src/install_target.rs` install targets (system, arch, package manager) & the host's own
- `crates/bertbox/src/mime.rs` MIME type detection
- `crates/bertbox/src/paths.rs` paths correct by construction (relative paths that cannot escape their root)
- `crates/bertbox/src/picker.rs` terminal picker
- `crates/bertbox/src/pool.rs` worker thread pool
- `crates/bertbox/src/source.rs` stdin or file input
- `crates/bertbox/src/urls.rs` URL parsing & extraction
- `crates/bertbox/src/walk.rs` directory walking
- `crates/bertbox/src/yaml.rs` YAML read into JSON values & written in block style

Wrappers for external programs and services.
- `crates/bertbox/src/clipboard.rs` clipboard copy & paste
- `crates/bertbox/src/ffmpeg.rs` using ffmpeg & ffprobe
- `crates/bertbox/src/git.rs` using git
- `crates/bertbox/src/mkvmerge.rs` using mkvmerge
- `crates/bertbox/src/sqlite.rs` SQLite databases
- `crates/bertbox/src/tmux.rs` using tmux
- `crates/bertbox/src/wayland.rs` the Wayland session

### CLI
- When stdin is a TTY, a CLI takes its input only from its arguments.
- A tool is self-documenting: its own output teaches everything needed to use it, without reading its source or outside docs.
- A tool that defines its own plain-text file format documents that format in a `docs` subcommand.
