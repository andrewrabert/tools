//! Syntax highlighting in the terminal's own colors.

use std::path::Path;

use anyhow::{Error, anyhow};
use bat::PrettyPrinter;
use bat::line_range::{LineRange, LineRanges};

/// Text to highlight, in the syntax its variant gives.
pub enum Text<'a> {
    /// The first `lines` lines of a file, in the syntax its name and first line tell.
    File {
        path: &'a Path,
        lines: usize,
    },
    Markdown(&'a str),
}

/// Whether highlighted text carries ANSI colors.
pub enum Color {
    Always,
    Never,
}

/// Why highlighting stopped, and the text highlighted until then.
pub struct Failure {
    pub highlighted: String,
    pub error: Error,
}

impl Text<'_> {
    pub fn highlight(&self, color: &Color) -> Result<String, Failure> {
        let mut printer = PrettyPrinter::new();
        let name = match self {
            Self::File { path, lines } => {
                printer
                    .input_file(path)
                    .line_ranges(LineRanges::from(vec![LineRange::new(1, *lines)]));
                path.display().to_string()
            }
            Self::Markdown(text) => {
                let syntax = "Markdown";
                printer.input_from_bytes(text.as_bytes()).language(syntax);
                syntax.to_owned()
            }
        };
        let mut highlighted = String::new();
        let error = match printer
            .colored_output(matches!(color, Color::Always))
            .theme("ansi")
            .print_with_writer(Some(&mut highlighted))
        {
            Ok(true) => return Ok(highlighted),
            Ok(false) => anyhow!("highlighting {name} failed"),
            Err(error) => Error::new(error).context(format!("highlighting {name}")),
        };
        Err(Failure { highlighted, error })
    }
}
