use std::ffi::OsString;

use clap::Args as ClapArgs;

#[derive(ClapArgs)]
#[command(
    about = "Run a Rune script",
    after_help = "\
A script starts at `pub fn main()`, or at `pub fn main(args)` to take ARGS as a vector of strings.
--code is run as the body of a function, so it needs no main.
Either can reach files, processes and the network. These modules are available:
  cli, date, directory, env, files, hash, host, ini, jinja, json, path, process, regex, script, symlink, temp, terminal, toml, user, uuid, yaml: described by --docs
  std, base64, fs, http, rand, signal, time: described at https://docs.rs/rune-modules

What the script prints goes to stdout, followed by the value it returns, in debug form, unless that is ().
A script that does not compile, panics, or returns an Err prints why to stderr and exits 1, or 2 for wrong arguments to its `cli` command.

The language is described at https://rune-rs.github.io/book/
The `rune` tool checks, tests, formats and documents scripts.

Examples:
  runex -c '(1..=10).iter().sum::<i64>()'
  runex script.rn first second
  echo 'pub fn main() { println!(\"hello\") }' | runex"
)]
pub struct Runex {
    /// Rune file to run, or - for stdin [default: stdin, unless it is a terminal]
    /// and the arguments for its main, where options after FILE belong too
    // One argument, as an option right after FILE would otherwise be taken for one of this tool.
    #[arg(
        value_names = ["FILE", "ARGS"],
        num_args = 0..,
        trailing_var_arg = true,
        conflicts_with = "code"
    )]
    pub script: Vec<OsString>,
    /// Rune code to run
    #[arg(short, long, value_name = "CODE")]
    pub code: Option<String>,
    /// Print the reference of the modules for files, processes, users, the terminal and the command line
    #[arg(long, exclusive = true)]
    pub docs: bool,
}
