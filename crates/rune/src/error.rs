//! Why an operation of a script failed.

use std::error::Error as _;
use std::io;
use std::path::{Path, PathBuf};

use rune::alloc::fmt::TryWrite;
use rune::runtime::{Formatter, VmResult};
use rune::{Any, ContextError, Module, vm_write};

#[derive(Any, Debug, thiserror::Error)]
#[rune(item = ::error)]
pub enum Error {
    #[error("{action} {}", path.display())]
    Path {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("copying {} to {}", from.display(), to.display())]
    Copy {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is not UTF-8", .0.display())]
    PathEncoding(PathBuf),
    #[error("creating a symlink at {}", path.display())]
    Symlink {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{pattern:?} is not a glob pattern")]
    Pattern {
        pattern: String,
        #[source]
        source: glob::PatternError,
    },
    /// Its message shows the pattern and where it goes wrong.
    #[error(transparent)]
    Regex(#[from] regex::Error),
    #[error("not INI: {0}")]
    Ini(String),
    #[error("section {0:?} would not read back the same in this INI format")]
    IniSection(String),
    #[error("key {key:?} of section {section:?} would not read back the same in this INI format")]
    IniKey { section: String, key: String },
    #[error("{path} does not compile: {report}")]
    Compile { path: String, report: String },
    #[error("{path} has no function {name}")]
    NoFunction { path: String, name: String },
    #[error("the script was not started from a file")]
    NotStartedFromFile,
    #[error("setting up the modules of a script")]
    Context(#[source] ContextError),
    /// Its source names the template and line.
    #[error("rendering a template")]
    Jinja(#[from] minijinja::Error),
    #[error("reading environment variables from {}", path.display())]
    EnvFile {
        path: PathBuf,
        #[source]
        source: dotenvy::Error,
    },
    #[error("{text:?} is not {what}")]
    Date {
        text: String,
        what: &'static str,
        #[source]
        source: jiff::Error,
    },
    #[error("going past the dates there are")]
    DateRange(#[source] jiff::Error),
    #[error("not JSON")]
    JsonRead(#[source] serde_json::Error),
    #[error("this cannot be written as JSON")]
    JsonWrite(#[source] serde_json::Error),
    #[error("not TOML")]
    TomlRead(#[from] toml::de::Error),
    #[error("this cannot be written as TOML")]
    TomlWrite(#[from] toml::ser::Error),
    #[error("not YAML")]
    YamlRead(#[from] serde_saphyr::Error),
    #[error("this cannot be written as YAML")]
    YamlWrite(#[from] serde_saphyr::SerializeError),
    #[error("walking a directory")]
    Walk(#[from] walkdir::Error),
    #[error("creating something temporary")]
    Temporary(#[source] io::Error),
    #[error("{0} is not a directory")]
    NotADirectory(String),
    #[error("{0:o} is not a file mode")]
    Mode(i64),
    #[error("running {command}")]
    Run {
        command: String,
        #[source]
        source: io::Error,
    },
    #[error("{command} exited with {exit_code}{}{stderr}", if stderr.is_empty() { "" } else { ": " })]
    Exit {
        command: String,
        exit_code: i64,
        stderr: String,
    },
    #[error("the output of {command} is not UTF-8; capture it with Output::CaptureBytes")]
    OutputEncoding { command: String },
    #[error("{0:?} is not a command")]
    CommandLine(String),
    #[error("{0:?} cannot name an environment variable")]
    VariableName(String),
    #[error("the value of environment variable {0} cannot hold a NUL")]
    VariableValue(String),
    #[error("environment variable {0} is not UTF-8")]
    VariableEncoding(String),
    #[error("locating the home directory")]
    Home(#[source] io::Error),
    #[error("XDG_RUNTIME_DIR is not set")]
    RuntimeDirectory,
    #[error("the hostname is not UTF-8")]
    HostnameEncoding,
    #[error("looking up {what}")]
    Lookup {
        what: String,
        #[source]
        source: io::Error,
    },
    #[error("there is no user {0}")]
    NoUser(u32),
    #[error("writing to the terminal")]
    Terminal(#[source] io::Error),
    #[error(transparent)]
    Memory(#[from] rune::alloc::Error),
}

impl Error {
    /// For `map_err` on what `action` did with `path`.
    pub fn path(action: &'static str, path: impl AsRef<Path>) -> impl FnOnce(io::Error) -> Self {
        let path = path.as_ref().to_owned();
        move |source| Self::Path {
            action,
            path,
            source,
        }
    }

    /// The error followed by everything that caused it.
    #[rune::function(keep, protocol = DISPLAY_FMT)]
    fn display(&self, formatter: &mut Formatter) -> VmResult<()> {
        rune::vm_try!(vm_write!(formatter, "{self}"));
        let mut cause = self.source();
        while let Some(error) = cause {
            rune::vm_try!(vm_write!(formatter, ": {error}"));
            cause = error.source();
        }
        VmResult::Ok(())
    }

    #[rune::function(keep, protocol = DEBUG_FMT)]
    fn debug(&self, formatter: &mut Formatter) -> VmResult<()> {
        self.display(formatter)
    }
}

/// Errors.
#[rune::module(::error)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.ty::<Error>()?;
    module.function_meta(Error::display__meta)?;
    module.function_meta(Error::debug__meta)?;
    Ok(module)
}
