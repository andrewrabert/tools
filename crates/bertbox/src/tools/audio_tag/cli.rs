use std::path::PathBuf;

use clap::Args as ClapArgs;

use crate::source::Source;

#[derive(ClapArgs)]
#[command(about = "Dump and restore music tags to/from JSON")]
pub struct AudioTag {
    #[arg(
        short = 'i',
        long,
        value_name = "FILE",
        help = "input JSON file for replace/merge (use \"-\" for stdin)"
    )]
    pub input: Option<Source>,
    #[arg(
        short = 'o',
        long,
        value_name = "FILE",
        help = "output JSON file for dump (default: stdout)"
    )]
    pub output: Option<PathBuf>,
    #[arg(
        long,
        help = "merge mode: only update/delete specified tags (requires -i)"
    )]
    pub merge: bool,
    #[arg(
        short = 'S',
        long,
        help = "structured output: group by directory with album/albumartist at top level"
    )]
    pub structured: bool,
    #[arg(
        short = 's',
        long = "set",
        num_args = 2,
        value_names = ["TAG", "VALUE"],
        help = "set tag to value (can be specified multiple times)"
    )]
    pub set: Vec<String>,
    #[arg(
        short = 'd',
        long,
        value_name = "TAG",
        help = "delete tag (can be specified multiple times)"
    )]
    pub delete: Vec<String>,
    #[arg(
        short = 'g',
        long,
        value_name = "PATTERN",
        conflicts_with_all = ["input", "output", "merge", "structured", "set", "delete", "tui"],
        help = "print the values of tags matching PATTERN, one per line; PATTERN is a glob (can be specified multiple times)"
    )]
    pub get: Vec<String>,
    #[arg(
        short = 'l',
        long,
        conflicts_with_all = ["input", "output", "merge", "structured", "set", "delete", "tui"],
        help = "print tag names, one per line per file; all of them, or those matching --get"
    )]
    pub list: bool,
    #[arg(
        short = 'T',
        long,
        help = "launch interactive TUI for browsing and editing tags"
    )]
    pub tui: bool,
    #[arg(
        value_name = "PATH",
        help = "music file(s) or directory for dump/get/list/set mode"
    )]
    pub paths: Vec<PathBuf>,
}
