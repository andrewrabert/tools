use std::fs;
use std::process::ExitCode;

use anyhow::{Context, Result};
use byte_unit::{Byte, Unit, UnitType};
use clap::Args as ClapArgs;

use crate::tools::Tool;

const MEMINFO: &str = "/proc/meminfo";
const FIELDS: [&str; 2] = ["Dirty:", "Writeback:"];

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct PendingSync {}

impl Tool for PendingSync {
    const ABOUT: &'static str = "Print how much data is waiting to be written to disk";

    fn run(self) -> ExitCode {
        match run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

fn run() -> Result<()> {
    let meminfo = fs::read_to_string(MEMINFO).with_context(|| format!("reading {MEMINFO}"))?;
    let mut kibibytes = 0;
    for line in meminfo.lines() {
        let mut fields = line.split_whitespace();
        if !fields.next().is_some_and(|name| FIELDS.contains(&name)) {
            continue;
        }
        let value = fields
            .next()
            .with_context(|| format!("{MEMINFO} line has no value: {line:?}"))?;
        kibibytes += value
            .parse::<u64>()
            .with_context(|| format!("parsing {MEMINFO} line {line:?}"))?;
    }
    println!(
        "{:.1}",
        Byte::from_u64_with_unit(kibibytes, Unit::KiB)
            .context("pending data size is out of range")?
            .get_appropriate_unit(UnitType::Binary)
    );
    Ok(())
}
