//! Jinja templates, as every tool renders them.
//!
//! Beyond stock minijinja there are Python's string, list and dictionary methods, and these globals:
//! - `ENV`: environment variables
//! - `now`, `lipsum`, `randrange`, `cycler`, `joiner` (minijinja-contrib)
use std::path::PathBuf;
use std::{env, fs, io};

use minijinja::syntax::SyntaxConfig;
use minijinja::{AutoEscape, Environment, Error, ErrorKind, UndefinedBehavior, Value};

/// The name of a template that is not a file.
pub const STRING_TEMPLATE: &str = "<string>";

/// Loads templates by path. One that a template names is relative to that template, or to
/// `directory` if it is not a file.
///
/// # Errors
///
/// When the syntax cannot be configured.
pub fn environment(directory: PathBuf) -> Result<Environment<'static>, Error> {
    let mut environment = Environment::new();
    environment.set_debug(true);
    let variables = env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    environment.add_global("ENV", Value::from_pairs(variables));
    minijinja_contrib::add_to_environment(&mut environment);
    environment.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
    environment.set_auto_escape_callback(|_| AutoEscape::None);
    environment.set_undefined_behavior(UndefinedBehavior::Strict);
    environment.set_syntax(
        SyntaxConfig::builder()
            .keep_trailing_newline(true)
            .build()?,
    );
    environment.set_path_join_callback(move |name, parent| {
        let path = PathBuf::from(parent)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(&directory)
            .join(name);
        fs::canonicalize(&path)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned()
            .into()
    });
    environment.set_loader(|path| match fs::read_to_string(path) {
        Ok(source) => Ok(Some(source)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => {
            Err(Error::new(ErrorKind::TemplateNotFound, "cannot find template").with_source(error))
        }
    });
    Ok(environment)
}
