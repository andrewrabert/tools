use std::ffi::{OsStr, OsString};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode};

use bertbox_rune::{Printing, Scripts};
use clap::Args as ClapArgs;

use crate::dispatch;
use crate::tools::Tool;

const PROGRAM: &str = "rune";

#[derive(ClapArgs)]
#[command(
    about = "Check, test, format, document and run Rune code (upstream rune)",
    disable_help_flag = true,
    disable_version_flag = true
)]
pub struct Rune {
    /// Arguments of Rune's own command line
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<OsString>,
}

impl Rune {
    /// Becomes Rune's own command line, when the process was started as `rune`.
    ///
    /// That command line reads its arguments from the process, so it cannot be given any.
    pub fn become_started(args: &[OsString]) {
        let program = args.first().map(Path::new).and_then(Path::file_name);
        if program != Some(OsStr::new(PROGRAM)) {
            return;
        }
        ::rune::cli::Entry::new()
            .about("The Rune Language Interpreter, with the modules of bertbox")
            .context(&mut |options| {
                let printing = if options.capture.is_some() {
                    Printing::Captured
                } else {
                    Printing::Stdout
                };
                bertbox_rune::context(&Scripts::default(), printing)
            })
            .run()
    }
}

impl Tool for Rune {
    fn run(self) -> ExitCode {
        let error: anyhow::Error = match dispatch::program() {
            Ok(program) => Command::new(program)
                .arg0(PROGRAM)
                .args(self.args)
                .exec()
                .into(),
            Err(error) => error,
        };
        eprintln!("Error: {:?}", error.context("starting rune"));
        ExitCode::FAILURE
    }
}
