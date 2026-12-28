use std::process::ExitCode;

use anyhow::{Context, Result};

use clap::Args as ClapArgs;

use crate::tools::Tool;

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct Qrencode {
    /// Text to encode
    text: String,
}

impl Tool for Qrencode {
    const ABOUT: &'static str = "Print text as a QR code to the terminal (upstream qrcode)";

    fn run(self) -> Result<ExitCode> {
        let code = ::qrcode::QrCode::new(self.text.as_bytes()).context("encoding QR code")?;
        print!(
            "{}",
            code.render()
                .dark_color("\x1b[7m  \x1b[0m")
                .light_color("\x1b[49m  \x1b[0m")
                .build()
        );
        Ok(ExitCode::SUCCESS)
    }
}
