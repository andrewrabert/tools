use clap::Args as ClapArgs;

#[derive(ClapArgs)]
#[command(about = <Self as crate::tools::Tool>::ABOUT)]
pub struct B64d {
    #[arg(value_name = "TEXT")]
    pub text: Vec<String>,
}

#[derive(ClapArgs)]
#[command(about = <Self as crate::tools::Tool>::ABOUT)]
pub struct B64e {
    #[arg(value_name = "TEXT")]
    pub text: Option<String>,
}
