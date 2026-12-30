use std::path::PathBuf;

use clap::Args as ClapArgs;

#[derive(ClapArgs)]
#[command(
    about = <Self as crate::tools::Tool>::ABOUT,
    long_about = "Move photos and videos into a library by the day they were taken\n\n\
        Each file goes to Photos/YYYY/MM/DD or Videos/YYYY/MM/DD in the library, or to the \
        directory unknown when nothing tells its day. The day comes from the file's EXIF \
        metadata, else its container metadata, else its name. Camera catalogs (.ctg) are \
        deleted. Afterwards immich-sol scan has Immich pick up the changes."
)]
pub struct CameraOrganize {
    #[arg(
        required = true,
        value_name = "PATH",
        help = "files, or directories to search for them"
    )]
    pub paths: Vec<PathBuf>,
    #[arg(
        long,
        value_name = "PATH",
        default_value = "/storage/Personal Creations",
        help = "library directory"
    )]
    pub target: PathBuf,
    #[arg(
        short = 'd',
        long,
        help = "show what would be done without making changes"
    )]
    pub dry_run: bool,
    #[arg(
        long,
        help = "copy photos and videos instead of moving them, and keep camera catalogs"
    )]
    pub copy: bool,
}
