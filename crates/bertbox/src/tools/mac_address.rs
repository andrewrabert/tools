//! Generate a random MAC address.

use std::fmt;
use std::process::ExitCode;

use anyhow::Result;

use clap::Args as ClapArgs;

use crate::tools::Tool;

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct MacAddress {}

impl Tool for MacAddress {
    const ABOUT: &'static str = "Print a random locally administered MAC address";

    fn run(self) -> Result<ExitCode> {
        println!("{}", Address::random());
        Ok(ExitCode::SUCCESS)
    }
}

/// A unicast, locally administered MAC address.
struct Address([u8; 6]);

impl Address {
    const MULTICAST: u8 = 0b0000_0001;
    const LOCALLY_ADMINISTERED: u8 = 0b0000_0010;

    fn random() -> Self {
        let mut octets: [u8; 6] = rand::random();
        octets[0] = (octets[0] & !Self::MULTICAST) | Self::LOCALLY_ADMINISTERED;
        Self(octets)
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, octet) in self.0.iter().enumerate() {
            if index != 0 {
                f.write_str(":")?;
            }
            write!(f, "{octet:02x}")?;
        }
        Ok(())
    }
}
