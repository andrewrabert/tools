use std::path::PathBuf;

use anyhow::{Error, Result, bail};
use clap::Args as ClapArgs;

use crate::source::Source;
use crate::tools::audio_tag::audio_file::AudioFile;
use crate::tools::audio_tag::document::Layout;
use crate::tools::audio_tag::dump::Dump;
use crate::tools::audio_tag::get::{Get, Output, Selection};
use crate::tools::audio_tag::retag::Retag;
use crate::tools::audio_tag::tags::{Change, TagName, Values};
use crate::tools::audio_tag::tui::App;

#[derive(ClapArgs)]
#[command(about = "Dump and restore music tags to/from JSON")]
pub struct AudioTag {
    #[arg(
        short = 'i',
        long,
        value_name = "FILE",
        help = "input JSON file for replace/merge (use \"-\" for stdin)"
    )]
    input: Option<Source>,
    #[arg(
        short = 'o',
        long,
        value_name = "FILE",
        help = "output JSON file for dump (default: stdout)"
    )]
    output: Option<PathBuf>,
    #[arg(
        long,
        help = "merge mode: only update/delete specified tags (requires -i)"
    )]
    merge: bool,
    #[arg(
        short = 's',
        long = "set",
        num_args = 2,
        value_names = ["TAG", "VALUE"],
        help = "set tag to value (can be specified multiple times)"
    )]
    set: Vec<String>,
    #[arg(
        short = 'd',
        long,
        value_name = "TAG",
        help = "delete tag (can be specified multiple times)"
    )]
    delete: Vec<String>,
    #[arg(
        short = 'T',
        long,
        help = "launch interactive TUI for browsing and editing tags"
    )]
    tui: bool,
    #[arg(
        value_name = "PATH",
        help = "music file(s) or directory for dump/get/list/set mode"
    )]
    paths: Vec<PathBuf>,
    #[command(flatten)]
    pub display: DisplayOptions,
}

/// What an invocation asks for.
pub enum Command {
    Tui(App),
    Get(Get),
    Retag(Retag),
    Dump(Dump),
}

impl TryFrom<AudioTag> for Command {
    type Error = Error;

    fn try_from(args: AudioTag) -> Result<Self> {
        let layout = if args.display.structured {
            Layout::Structured
        } else {
            Layout::Flat
        };
        if args.tui {
            let Ok([path]) = <[PathBuf; 1]>::try_from(args.paths) else {
                bail!("TUI mode requires exactly one path");
            };
            return Ok(Command::Tui(App::open(&path)?));
        }
        if args.display.list || !args.display.get.is_empty() {
            if args.paths.is_empty() {
                bail!("get mode requires file paths");
            }
            return Ok(Command::Get(Get {
                paths: args.paths,
                selection: Selection::new(&args.display.get)?,
                output: if args.display.list {
                    Output::Names
                } else {
                    Output::Values
                },
            }));
        }
        if !args.set.is_empty() || !args.delete.is_empty() {
            if args.paths.is_empty() {
                bail!("set mode requires file paths");
            }
            let sets = args
                .set
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[name, value]| Change::Set {
                    name: TagName::new(name),
                    values: Values::from(vec![value.clone()]),
                });
            let deletes = args.delete.iter().map(|name| Change::Delete {
                name: TagName::new(name),
            });
            return Ok(Command::Retag(Retag::Set {
                changes: sets.chain(deletes).collect(),
                files: args.paths.into_iter().map(AudioFile::at).collect(),
            }));
        }
        if let Some(input) = args.input {
            return Ok(Command::Retag(if args.merge {
                Retag::Merge { input, layout }
            } else {
                Retag::Replace { input, layout }
            }));
        }
        let Ok([path]) = <[PathBuf; 1]>::try_from(args.paths) else {
            bail!("dump mode requires exactly one path");
        };
        Ok(Command::Dump(Dump::new(&path, layout, args.output)?))
    }
}

impl Command {
    pub fn run(self) -> Result<()> {
        match self {
            Command::Tui(app) => app.run(),
            Command::Get(get) => get.run(),
            Command::Retag(retag) => retag.run(),
            Command::Dump(dump) => dump.run(),
        }
    }
}

#[derive(clap::Args, Debug)]
pub struct DisplayOptions {
    #[arg(
        short = 'S',
        long,
        help = "structured output: group by directory with album/albumartist at top level"
    )]
    structured: bool,
    #[arg(
        short = 'g',
        long,
        value_name = "PATTERN",
        conflicts_with_all = ["input", "output", "merge", "structured", "set", "delete", "tui"],
        help = "print the values of tags matching PATTERN, one per line; PATTERN is a glob (can be specified multiple times)"
    )]
    get: Vec<String>,
    #[arg(
        short = 'l',
        long,
        conflicts_with_all = ["input", "output", "merge", "structured", "set", "delete", "tui"],
        help = "print tag names, one per line per file; all of them, or those matching --get"
    )]
    list: bool,
}
