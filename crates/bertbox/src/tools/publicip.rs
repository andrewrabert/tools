use std::io::{self, Write};
use std::net::IpAddr;
use std::process::ExitCode;

use anyhow::Result;
use bertbox_icanhazip::Api;
use clap::Args as ClapArgs;

use crate::tools::Tool;

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct PublicIpv4 {}

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct PublicIpv6 {}

impl Tool for PublicIpv4 {
    const ABOUT: &'static str = "Print the public IPv4 address";

    fn run(self) -> Result<ExitCode> {
        run(|api| Ok(api.ipv4()?.into()))?;
        Ok(ExitCode::SUCCESS)
    }
}

impl Tool for PublicIpv6 {
    const ABOUT: &'static str = "Print the public IPv6 address";

    fn run(self) -> Result<ExitCode> {
        run(|api| Ok(api.ipv6()?.into()))?;
        Ok(ExitCode::SUCCESS)
    }
}

fn run(address: impl FnOnce(&Api) -> Result<IpAddr>) -> Result<()> {
    let api = Api::new()?;
    let address = address(&api)?;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{address}")?;
    stdout.flush()?;
    Ok(())
}
