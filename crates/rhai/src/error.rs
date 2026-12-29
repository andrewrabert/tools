//! Why an operation of a script failed.

use std::error::Error as _;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use rhai::{EvalAltResult, Position};

#[derive(Debug, thiserror::Error)]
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
    #[error("the regex has no group {0}")]
    NoGroup(i64),
    #[error("the regex has no group named {0:?}")]
    NoNamedGroup(String),
    #[error("not INI: {0}")]
    Ini(String),
    #[error("parsing YAML")]
    YamlParse(#[source] serde_saphyr::Error),
    #[error("writing YAML")]
    YamlWrite(#[source] serde_saphyr::ser::Error),
    #[error("parsing TOML")]
    TomlParse(#[source] toml::de::Error),
    #[error("writing TOML")]
    TomlWrite(#[source] toml::ser::Error),
    #[error("{0:?} is not a single character")]
    NotACharacter(String),
    #[error("an INI format needs a separator")]
    NoSeparator,
    #[error("section {0:?} would not read back the same in this INI format")]
    IniSection(String),
    #[error("key {key:?} of section {section:?} would not read back the same in this INI format")]
    IniKey { section: String, key: String },
    #[error("the script was not started from a file")]
    NotStartedFromFile,
    #[error("reading environment variables from {}", path.display())]
    EnvFile {
        path: PathBuf,
        #[source]
        source: dotenvy::Error,
    },
    #[error("walking a directory")]
    Walk(#[from] walkdir::Error),
    #[error("creating something temporary")]
    Temporary(#[source] io::Error),
    #[error("{0} is not a directory")]
    NotADirectory(String),
    #[error("{0:o} is not a file mode")]
    Mode(i64),
    #[error("invalid open mode {0:?}; expected \"w\" (truncate) or \"a\" (append)")]
    OpenMode(String),
    #[error("{} is closed", .0.display())]
    Closed(PathBuf),
    #[error("invalid exit code {0}; expected 0 to 255")]
    ExitCode(i64),
    #[error("{0} is not a string")]
    NotAString(&'static str),
    #[error("{0} is neither a string nor a blob")]
    NotContents(&'static str),
    #[error("{0} cannot be a number of values")]
    ValueCount(i64),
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
    #[error("the output of {command} is not UTF-8; capture it with process::CAPTURE_BYTES")]
    OutputEncoding { command: String },
    #[error("{0} was not captured")]
    NotCaptured(&'static str),
    #[error("{0} was not captured as text")]
    NotCapturedAsText(&'static str),
    #[error("{0:?} is not a command")]
    CommandLine(String),
    #[error("{0:?} cannot name an environment variable")]
    VariableName(String),
    #[error("the value of environment variable {0} cannot hold a NUL")]
    VariableValue(String),
    #[error("environment variable {0} is not UTF-8")]
    VariableEncoding(String),
    #[error("locating the program that runs the script")]
    Executable(#[source] io::Error),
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
    /// A mistake in how the script declares its command line.
    #[error("{0}")]
    Declaration(String),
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
}

/// What a script catches: the error followed by everything that caused it.
impl From<Error> for Box<EvalAltResult> {
    fn from(error: Error) -> Self {
        let mut message = error.to_string();
        let mut cause = error.source();
        while let Some(reason) = cause {
            let _ = write!(message, ": {reason}");
            cause = reason.source();
        }
        Self::new(EvalAltResult::ErrorRuntime(message.into(), Position::NONE))
    }
}
