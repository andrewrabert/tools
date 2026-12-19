use std::ffi::OsString;

use clap::Args as ClapArgs;

#[derive(ClapArgs)]
#[command(
    about = <Self as crate::tools::Tool>::ABOUT,
    after_help = "\
A script runs from its top, then from `fn main()`, or `fn main(args)` to take ARGS as an array of strings, if it has one.
--code is run as a script of its own, without ARGS.
Either can reach files, processes, users, the terminal and the command line through the modules --docs describes.
A relative `import` path is found from the directory of FILE, whichever module imports it.

What the script prints goes to stdout, followed by the value it ends with, in debug form, unless that is ().
A script that does not compile or throws prints why to stderr and exits 1, or 2 for wrong arguments to its `cli` command.

The language is described at https://rhai.rs/book/

Examples:
  rhaix -c '[1, 2, 3, 4].reduce(|sum, n| sum + n, 0)'
  rhaix script.rhai first second
  echo 'print(\"hello\")' | rhaix"
)]
pub struct Rhaix {
    /// Rhai file to run, or - for stdin [default: stdin, unless it is a terminal]
    /// and the arguments for its main, where options after FILE belong too
    // One argument, as an option right after FILE would otherwise be taken for one of this tool.
    #[arg(
        value_names = ["FILE", "ARGS"],
        num_args = 0..,
        trailing_var_arg = true,
        conflicts_with = "code"
    )]
    pub script: Vec<OsString>,
    /// Rhai code to run
    #[arg(short, long, value_name = "CODE")]
    pub code: Option<String>,
    /// Print the reference of the modules for files, processes, users, the terminal and the command line
    #[arg(long, exclusive = true)]
    pub docs: bool,
}
