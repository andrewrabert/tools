mod cache;
mod cli;
mod compare;
mod convert;
mod encode;
mod exif;
mod fixcolorspace;
mod mime;
mod mozjpeg;
mod optim;
mod optimize;
mod probe;
mod process;
mod svg;
mod temp;
mod walk;

use std::path::Path;
use std::process::ExitCode;

use anyhow::{Result, bail};

use crate::tools::Tool;
use crate::tools::img::cli::MetadataCommand;
pub use crate::tools::img::cli::{Compare, Convert, Fixcolorspace, Metadata, Optim};

fn report(result: Result<ExitCode>) -> ExitCode {
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("Error: {error:?}");
            ExitCode::FAILURE
        }
    }
}

impl Tool for Compare {
    const ABOUT: &'static str = "Print a hash of each image's decoded pixels";

    fn run(self) -> ExitCode {
        report(compare::run(&self))
    }
}

impl Tool for Convert {
    const ABOUT: &'static str = "Convert or resize images";

    fn run(self) -> ExitCode {
        report(convert::run(&self))
    }
}

impl Tool for Fixcolorspace {
    const ABOUT: &'static str = "Recode PNGs whose pixels are gray but stored as color";

    fn run(self) -> ExitCode {
        report(fixcolorspace::run(&self))
    }
}

impl Tool for Metadata {
    const ABOUT: &'static str = "Copy metadata between images";

    fn run(self) -> ExitCode {
        report(metadata(self))
    }
}

impl Tool for Optim {
    const ABOUT: &'static str = "Losslessly shrink images in place";

    fn run(self) -> ExitCode {
        report(optim::run(&self))
    }
}

fn metadata(args: Metadata) -> Result<ExitCode> {
    match args.command {
        MetadataCommand::Copy { source, target } => {
            require_file(&source)?;
            require_file(&target)?;
            exif::copy_metadata(&source, &target)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

pub fn require_file(path: &Path) -> Result<()> {
    if path.is_file() {
        Ok(())
    } else if path.is_dir() {
        bail!("path must be a file: {}", path.display())
    } else {
        bail!("invalid path: {}", path.display())
    }
}
