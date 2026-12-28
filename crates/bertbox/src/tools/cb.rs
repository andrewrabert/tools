use std::io::{self, Read, Write};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Args as ClapArgs;

use crate::clipboard;
use crate::tools::Tool;

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct Cbcopy {}

impl Tool for Cbcopy {
    const ABOUT: &'static str = "Copy stdin to the clipboard";

    fn run(self) -> Result<ExitCode> {
        copy()?;
        Ok(ExitCode::SUCCESS)
    }
}

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct Cbpaste {}

impl Tool for Cbpaste {
    const ABOUT: &'static str = "Print the clipboard";

    fn run(self) -> Result<ExitCode> {
        paste()?;
        Ok(ExitCode::SUCCESS)
    }
}

fn copy() -> Result<()> {
    let mut data = Vec::new();
    io::stdin()
        .lock()
        .read_to_end(&mut data)
        .context("reading stdin")?;
    clipboard::copy(&data)
}

fn paste() -> Result<()> {
    let data = clipboard::paste()?;
    let mut stdout = io::stdout().lock();
    stdout.write_all(&data).context("writing stdout")?;
    stdout.flush().context("writing stdout")
}
