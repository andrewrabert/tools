//! Python scripts, in Monty, that can act on the machine they run on: its files, processes, users,
//! environment and command line.

mod arguments;
mod bertbox;
mod cli;
mod directory;
mod env;
mod error;
mod files;
mod filesystem;
mod getpass;
mod host;
mod machine;
mod printed;
mod process;
mod script;
mod symlink;
mod user;

pub use crate::printed::Printed;
pub use crate::script::{Script, Stopped};

/// The reference of what a script can use, in Markdown.
pub const DOCS: &str = include_str!("docs.md");

#[cfg(test)]
mod tests;
