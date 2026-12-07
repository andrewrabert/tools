mod audio_file;
mod cli;
mod document;
mod dump;
mod field;
mod get;
mod retag;
mod tags;
mod tui;

use std::process::ExitCode;

use crate::tools::Tool;
pub use crate::tools::audio_tag::cli::AudioTag;
use crate::tools::audio_tag::cli::Command;

impl Tool for AudioTag {
    fn run(self) -> ExitCode {
        match Command::try_from(self).and_then(Command::run) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}
