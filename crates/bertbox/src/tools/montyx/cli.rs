use std::ffi::OsString;

use clap::Args as ClapArgs;

#[derive(ClapArgs)]
#[command(
    about = "Run a Python script that acts on the machine, in Monty",
    after_help = "\
Monty runs a subset of Python: only part of the standard library and no third-party packages.
The script can reach files, environment variables and processes, and import the modules next to it.
Modules of the standard library that Monty lacks are added in part, such as shutil and asyncio_subprocess,
and the bertbox module has the rest: cli, env, files, process, symlink, user.
--docs describes both, and what Monty lacks. The `monty` tool runs Python in a sandbox instead.

What the script prints goes to stdout, followed by the value of its last expression unless that is None.
An uncaught exception prints its traceback to stderr and exits 1; SystemExit exits as it says.

Examples:
  montyx -c 'import socket; socket.gethostname()'
  montyx script.py first second
  echo 'print(1 + 1)' | montyx"
)]
pub struct Montyx {
    /// Python file to run, or - for stdin [default: stdin, unless it is a terminal]
    /// and the arguments for its command line, where options after FILE belong too
    // One argument, as an option right after FILE would otherwise be taken for one of this tool.
    #[arg(
        value_names = ["FILE", "ARGS"],
        num_args = 0..,
        trailing_var_arg = true,
        conflicts_with = "code"
    )]
    pub script: Vec<OsString>,
    /// Python code to run
    #[arg(short, long, value_name = "CODE")]
    pub code: Option<String>,
    /// Print the reference of the added modules and of what Monty lacks
    #[arg(long, exclusive = true)]
    pub docs: bool,
}
