//! What Rhai scripts can do to the machine they run on: files, processes, users, the terminal
//! and the command line.

mod arguments;
mod cli;
mod contents;
mod directory;
mod docs;
mod env;
mod error;
mod files;
mod host;
mod ini;
mod log;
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

use std::cell::Cell;

use rhai::{Dynamic, Engine, LexError, Module, Token};

use crate::script::Started;
use crate::stream::Stream;

pub use crate::cli::{Command, Stopped};
pub use crate::docs::docs;
pub use crate::log::LogLevel;
pub use crate::process::Exit;

/// The modules of this crate, by the name a script uses each under.
fn modules() -> [(&'static str, Module); 19] {
    [
        ("cli", cli::module()),
        ("directory", directory::module()),
        ("env", env::module()),
        ("files", files::module()),
        ("host", host::module()),
        ("ini", ini::module()),
        ("log", log::module()),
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
/// deep the module that imports them. Log messages below `log_level` are suppressed.
///
/// Rhai's built-in `print` and `debug` are disabled in favor of `stdout`, `stderr`, and `log`.
#[must_use]
pub fn engine(file: Option<&Path>, log_level: LogLevel) -> Engine {
    let mut engine = Engine::new();
    // A script nests as deeply as its author writes it; the limit on calls still stops recursion.
    engine.set_max_expr_depths(0, 0);
    for (name, module) in modules() {
        engine.register_static_module(name, module.into());
    }
    engine.set_default_tag(Dynamic::from(Started {
        file: file.map(|file| file.to_string_lossy().into_owned()),
        log_level,
    }));
    let after_path_separator = Cell::new(false);
    #[expect(deprecated, reason = "Rhai marks unstable hooks as deprecated")]
    engine
        .on_var(|name, _, context| {
            Ok(Stream::named(name)
                .filter(|_| !context.scope().contains(name))
                .map(Dynamic::from))
        })
        // Not `disable_symbol`, which would also disable `log::debug` because Rhai reserves `debug`
        // even in module paths.
        .on_parse_token(move |token, _, _| {
            let in_module = after_path_separator.replace(token == Token::DoubleColon);
            let instead = match &token {
                Token::Reserved(name) if in_module && **name == "debug" => {
                    return Token::Identifier(name.clone());
                }
                Token::Reserved(name) if !in_module && **name == "print" => "stdout.writeln",
                Token::Reserved(name) if !in_module && **name == "debug" => "log::debug",
                _ => return token,
            };
            let name = token.to_string();
            let message = format!("'{name}' is disabled; use {instead}");
            Token::LexError(LexError::ImproperSymbol(name, message).into())
        });
    if let Some(file) = file {
        let directory = file.parent().unwrap_or_else(|| Path::new("."));
        engine.set_module_resolver(rhai::module_resolvers::FileModuleResolver::new_with_path(
            directory,
        ));
    }
    engine
}

#[cfg(test)]
mod tests;
