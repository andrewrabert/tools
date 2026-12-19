mod opf;
mod report;

pub use report::Report;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::Args as ClapArgs;

use crate::tools::Tool;

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct EpubMetadata {
    #[arg(value_name = "EPUBFILE")]
    epub: PathBuf,
}

impl Tool for EpubMetadata {
    const ABOUT: &'static str = "Print an EPUB's metadata as epubmeta does";

    fn run(self) -> ExitCode {
        let printed = || -> Result<()> {
            let report = Report::read(&self.epub)?;
            write!(io::stdout().lock(), "{report}")?;
            Ok(())
        };
        match printed() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}
