use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Args as ClapArgs;

use crate::tools::Tool;
use crate::urls::{Scheme, unique_urls};

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct Urlextract {
    #[arg(value_name = "FILE")]
    file: Option<PathBuf>,
    #[arg(short = 'H', long, help = "print only the host of each URL")]
    host: bool,
    #[arg(
        short,
        long = "scheme",
        value_name = "SCHEME",
        default_values_t = [Scheme::HTTP, Scheme::HTTPS],
        help = "URL scheme to match (repeatable)"
    )]
    schemes: Vec<Scheme>,
}

impl Tool for Urlextract {
    const ABOUT: &'static str = "Print the unique URLs found in a file or stdin";

    fn run(self) -> ExitCode {
        match run(self.file, self.host, &self.schemes) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

fn run(file: Option<PathBuf>, host_only: bool, schemes: &[Scheme]) -> Result<()> {
    let data = if let Some(path) = file {
        fs::read(&path).with_context(|| format!("reading {}", path.display()))?
    } else {
        let mut data = Vec::new();
        io::stdin().lock().read_to_end(&mut data)?;
        data
    };
    let text = String::from_utf8_lossy(&data);
    let mut seen = HashSet::new();
    let mut stdout = io::stdout().lock();
    for url in unique_urls(&text) {
        let url = url?;
        if !schemes.contains(url.scheme()) {
            continue;
        }
        let item = if host_only {
            match url::Url::parse(&url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
            {
                Some(host) => host,
                None => continue,
            }
        } else {
            url.to_owned()
        };
        if seen.insert(item.clone()) {
            writeln!(stdout, "{item}")?;
        }
    }
    stdout.flush()?;
    Ok(())
}
