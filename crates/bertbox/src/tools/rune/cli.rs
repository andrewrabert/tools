use clap::Args as ClapArgs;

use crate::source::Source;

#[derive(ClapArgs)]
#[command(
    about = "Run a Rune script",
    after_help = "\
A script starts at `pub fn main()`, or at `pub fn main(args)` to take ARGS as a vector of strings.
--code is run as the body of a function, so it needs no main.
Either can reach files, processes and the network: the std, base64, fs, http, json, process, rand, signal, time and toml modules are available.

What the script prints goes to stdout, followed by the value it returns, in debug form, unless that is ().
A script that does not compile, panics, or returns an Err prints why to stderr and exits 1.

The language is described at https://rune-rs.github.io/book/

Examples:
  rune -c '(1..=10).iter().sum::<i64>()'
  rune script.rn first second
  echo 'pub fn main() { println!(\"hello\") }' | rune"
)]
pub struct Rune {
    /// Rune file to run, or - for stdin [default: stdin, unless it is a terminal]
    #[arg(value_name = "FILE", conflicts_with = "code")]
    pub script: Option<Source>,
    /// Arguments for the script's main
    #[arg(
        value_name = "ARGS",
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    pub args: Vec<String>,
    /// Rune code to run
    #[arg(short, long, value_name = "CODE")]
    pub code: Option<String>,
}
