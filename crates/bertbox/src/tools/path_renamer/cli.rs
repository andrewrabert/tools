use clap::Args as ClapArgs;

use crate::source::Source;

#[derive(ClapArgs)]
#[command(
    about = <Self as crate::tools::Tool>::ABOUT
)]
pub struct PathRenamer {
    #[arg(long, help = "suffix colliding targets with _ instead of failing")]
    pub allow_duplicates: bool,
    #[arg(value_name = "DATA", default_value = "-")]
    pub data: Source,
}
