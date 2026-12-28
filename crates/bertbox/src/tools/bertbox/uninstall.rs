use std::process::ExitCode;

use anyhow::Result;

use clap::Args as ClapArgs;

use crate::tools::Tool;
use crate::tools::bertbox::each::each_package;
use crate::tools::bertbox::packages::{self, Removal, Source};

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct Uninstall {
    /// Package to uninstall (repeatable)
    #[arg(value_name = "PACKAGE", required = true, value_parser = packages::parser())]
    packages: Vec<&'static Source>,
}

impl Tool for Uninstall {
    const ABOUT: &'static str = "Uninstall packages";

    fn run(self) -> Result<ExitCode> {
        Ok(each_package(&self.packages, |source, host| {
            if source.uninstall(source.selected_target(host)?)? == Removal::NotInstalled {
                tracing::warn!("not installed");
            }
            Ok(())
        }))
    }
}
