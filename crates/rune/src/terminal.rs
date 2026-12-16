//! Styled output, which loses its styling where a terminal would not show it.

use std::io::{self, IsTerminal, Write};

use anstyle::{AnsiColor, Style};
use rune::{Any, ContextError, Module};

use crate::error::Error;

#[derive(Any, Debug, Clone, Copy)]
#[rune(item = ::terminal)]
enum Color {
    #[rune(constructor)]
    Black,
    #[rune(constructor)]
    Red,
    #[rune(constructor)]
    Green,
    #[rune(constructor)]
    Yellow,
    #[rune(constructor)]
    Blue,
    #[rune(constructor)]
    Magenta,
    #[rune(constructor)]
    Cyan,
    #[rune(constructor)]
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

#[rune::function]
fn colored(text: &str, color: Color) -> String {
    let style = AnsiColor::from(color).on_default();
    format!("{style}{text}{style:#}")
}

#[rune::function]
fn bold(text: &str) -> String {
    let style = Style::new().bold();
    format!("{style}{text}{style:#}")
}

#[rune::function]
fn println(text: &str) -> Result<(), Error> {
    writeln!(anstream::stdout(), "{text}").map_err(Error::Terminal)
}

#[rune::function]
fn eprintln(text: &str) -> Result<(), Error> {
    writeln!(anstream::stderr(), "{text}").map_err(Error::Terminal)
}

#[rune::function]
fn stdin_is_terminal() -> bool {
    io::stdin().is_terminal()
}

#[rune::function]
fn stdout_is_terminal() -> bool {
    io::stdout().is_terminal()
}

#[rune::function]
fn stderr_is_terminal() -> bool {
    io::stderr().is_terminal()
}

/// The terminal.
#[rune::module(::terminal)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.ty::<Color>()?;
    module.function_meta(colored)?;
    module.function_meta(bold)?;
    module.function_meta(println)?;
    module.function_meta(eprintln)?;
    module.function_meta(stdin_is_terminal)?;
    module.function_meta(stdout_is_terminal)?;
    module.function_meta(stderr_is_terminal)?;
    Ok(module)
}
