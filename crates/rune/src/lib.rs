//! What Rune scripts can do to the machine they run on: files, processes, users, the
//! terminal and the command line.

mod arguments;
mod cli;
mod contents;
mod date;
mod directory;
mod env;
mod error;
mod files;
mod hash;
mod host;
mod ini;
mod jinja;
mod json;
mod path;
mod process;
mod regex;
mod script;
mod sorted;
mod symlink;
mod temp;
mod terminal;
mod toml;
mod user;
mod uuid;
mod yaml;

use rune::{Context, ContextError};

pub use crate::cli::Stopped;
pub use crate::script::{CompileError, Scripts};

/// The reference of the modules this crate defines, in Markdown.
pub const DOCS: &str = include_str!("docs.md");

/// Where what a script prints goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Printing {
    Stdout,
    /// To whoever runs the script, whose own module has to provide the printing functions.
    Captured,
}

/// Everything a script can use. The scripts it loads join `scripts`.
///
/// That is Rune's standard library, the modules of `rune-modules`, and the modules of this crate,
/// whose `json`, `process` and `toml` take the place of those in `rune-modules`.
///
/// # Errors
///
/// When two modules define the same item.
pub fn context(scripts: &Scripts, printing: Printing) -> Result<Context, ContextError> {
    let mut context = rune_modules::with_config(printing == Printing::Stdout)?;
    for module in [
        cli::module()?,
        date::module()?,
        directory::module()?,
        env::module()?,
        error::module()?,
        files::module()?,
        hash::module()?,
        host::module()?,
        ini::module()?,
        jinja::module()?,
        json::module()?,
        path::module()?,
        process::module()?,
        regex::module()?,
        script::module(scripts)?,
        symlink::module()?,
        temp::module()?,
        terminal::module()?,
        toml::module()?,
        user::module()?,
        uuid::module()?,
        yaml::module()?,
    ] {
        context.install(module)?;
    }
    Ok(context)
}

#[cfg(test)]
mod tests;
