mod opf;
mod report;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::Args as ClapArgs;

use crate::tools::Tool;
use crate::tools::epubmeta::opf::PackageDocument;
use crate::tools::epubmeta::report::Report;

#[derive(ClapArgs)]
#[command(about = "Print an EPUB's metadata as epubmeta does")]
pub struct EpubMetadata {
    #[arg(value_name = "EPUBFILE")]
    epub: PathBuf,
}

impl Tool for EpubMetadata {
    fn run(self) -> ExitCode {
        let printed = || -> Result<()> {
            let report = Report::from(PackageDocument::read(&self.epub)?);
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
