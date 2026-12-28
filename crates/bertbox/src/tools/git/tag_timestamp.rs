use std::process::ExitCode;

use anyhow::Result;
use clap::Args as ClapArgs;

use crate::git::{self, Git};
use crate::tools::Tool;

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct TagTimestamp {}

impl Tool for TagTimestamp {
    const ABOUT: &'static str = "List tags with their creation dates";

    fn run(self) -> Result<ExitCode> {
        git::run(&mut Git::cwd().command([
            "tag",
            "-l",
            "--format=%(refname:short) %(creatordate:iso8601)",
        ]))?;
        Ok(ExitCode::SUCCESS)
    }
}
