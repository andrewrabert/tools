//! What Rhai scripts can do to the machine they run on: files, processes, users, the terminal
//! and the command line.

mod arguments;
mod cli;
mod contents;
mod directory;
mod env;
mod error;
mod files;
mod host;
mod ini;
mod path;
mod process;
mod regex;
mod script;
mod stream;
mod symlink;
mod temp;
mod terminal;
mod toml;
mod user;
mod uuid;
mod value;
mod yaml;

use std::path::Path;

use rhai::{Dynamic, Engine, Module};

use crate::script::Started;

pub use crate::cli::{Command, Stopped};
pub use crate::process::Exit;
pub use crate::script::Purpose;

/// The reference of every module of this crate, in Markdown, which a test keeps as their code
/// documents them.
pub const DOCS: &str = include_str!("../docs.md");

/// The modules of this crate, by the name a script uses each under.
fn modules() -> [(&'static str, Module); 18] {
    [
        ("cli", cli::module()),
        ("directory", directory::module()),
        ("env", env::module()),
        ("files", files::module()),
        ("host", host::module()),
        ("ini", ini::module()),
        ("path", path::module()),
        ("process", process::module()),
        ("regex", regex::module()),
        ("script", script::module()),
        ("stream", stream::module()),
        ("symlink", symlink::module()),
        ("temp", temp::module()),
        ("terminal", terminal::module()),
        ("toml", toml::module()),
        ("user", user::module()),
        ("uuid", uuid::module()),
        ("yaml", yaml::module()),
    ]
}

/// Everything a script can use: Rhai's standard library and the modules of this crate.
///
/// A script started from `file` imports its modules from the directory `file` is in, however
/// deep the module that imports them. What it is started for decides whether its command line
/// gathers the candidates a shell completes its arguments with.
#[must_use]
pub fn engine(file: Option<&Path>, purpose: Purpose) -> Engine {
    let mut engine = Engine::new();
    // A script nests as deeply as its author writes it; the limit on calls still stops recursion.
    engine.set_max_expr_depths(0, 0);
    for (name, module) in modules() {
        engine.register_static_module(name, module.into());
    }
    engine.set_default_tag(Dynamic::from(Started {
        file: file.map(|file| file.to_string_lossy().into_owned()),
        purpose,
    }));
    engine.register_global_module(stream::constants().into());
    if let Some(file) = file {
        let directory = file.parent().unwrap_or_else(|| Path::new("."));
        engine.set_module_resolver(rhai::module_resolvers::FileModuleResolver::new_with_path(
            directory,
        ));
    }
    engine
}

#[cfg(test)]
mod docs;
#[cfg(test)]
mod tests;
