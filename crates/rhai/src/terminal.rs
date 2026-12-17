//! Styled output, which loses its styling where a terminal would not show it.

use anstyle::AnsiColor;
// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

#[derive(Debug, Clone, Copy)]
pub enum Color {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
}

impl From<Color> for AnsiColor {
    fn from(color: Color) -> Self {
        match color {
            Color::Black => Self::Black,
            Color::Red => Self::Red,
            Color::Green => Self::Green,
            Color::Yellow => Self::Yellow,
            Color::Blue => Self::Blue,
            Color::Magenta => Self::Magenta,
            Color::Cyan => Self::Cyan,
            Color::White => Self::White,
        }
    }
}

/// The terminal, whose styling is left out where it would not show.
#[export_module]
pub mod functions {
    use std::io::{self, IsTerminal, Write};

    use anstyle::{AnsiColor, Style};

    use crate::error::Error;

    /// A color of the text.
    pub type Color = super::Color;

    pub const BLACK: Color = Color::Black;
    pub const RED: Color = Color::Red;
    pub const GREEN: Color = Color::Green;
    pub const YELLOW: Color = Color::Yellow;
    pub const BLUE: Color = Color::Blue;
    pub const MAGENTA: Color = Color::Magenta;
    pub const CYAN: Color = Color::Cyan;
    pub const WHITE: Color = Color::White;

    pub fn colored(text: &str, color: Color) -> String {
        let style = AnsiColor::from(color).on_default();
        format!("{style}{text}{style:#}")
    }

    pub fn bold(text: &str) -> String {
        let style = Style::new().bold();
        format!("{style}{text}{style:#}")
    }

    /// Prints the text and a newline to stdout.
    #[rhai_fn(return_raw)]
    pub fn println(text: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(writeln!(anstream::stdout(), "{text}").map_err(Error::Terminal)?)
    }

    /// Prints the text and a newline to stderr.
    #[rhai_fn(return_raw)]
    pub fn eprintln(text: &str) -> Result<(), Box<EvalAltResult>> {
        Ok(writeln!(anstream::stderr(), "{text}").map_err(Error::Terminal)?)
    }

    /// Prints the text to stdout as it is, without a newline after it.
    #[rhai_fn(return_raw)]
    pub fn write(text: &str) -> Result<(), Box<EvalAltResult>> {
        let mut stdout = anstream::stdout();
        Ok(write!(stdout, "{text}")
            .and_then(|()| stdout.flush())
            .map_err(Error::Terminal)?)
    }

    pub fn stdin_is_terminal() -> bool {
        io::stdin().is_terminal()
    }

    pub fn stdout_is_terminal() -> bool {
        io::stdout().is_terminal()
    }

    pub fn stderr_is_terminal() -> bool {
        io::stderr().is_terminal()
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
