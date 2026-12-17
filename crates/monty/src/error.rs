//! Why something a script asked for failed, and the exception that tells the script.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use monty_types::{ExcType, MontyException};
use nix::errno::Errno;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: '{}'", described(source), path.display())]
    Path { path: PathBuf, source: io::Error },
    #[error("{} is not UTF-8", .0.display())]
    PathEncoding(PathBuf),
    #[error("{} is not UTF-8 text", .0.display())]
    TextEncoding(PathBuf),
    #[error("{0:o} is not a file mode")]
    Mode(u32),
    #[error("{}", described(.0))]
    Descriptor(io::Error),
    #[error("asking for a password: {}", described(.0))]
    Password(io::Error),
    #[error("running process {pid}: {}", described(source))]
    Program { pid: u32, source: io::Error },
    #[error("{:?} and {:?} are the same file", src, dst)]
    SameFile { src: PathBuf, dst: PathBuf },
    #[error("Cannot call rmtree on a symbolic link")]
    RmtreeSymlink,
    #[error("cannot determine number of cpus")]
    CpuCount,
    #[error("{0:?} cannot name an environment variable")]
    VariableName(String),
    #[error("the value of environment variable {0} cannot hold a NUL")]
    VariableValue(String),
    #[error("environment variable {0} is not UTF-8")]
    VariableEncoding(String),
    #[error("looking up {what}: {}", described(source))]
    Lookup { what: String, source: io::Error },
    /// No user or group is what was looked for.
    #[error("{0}")]
    NoEntry(String),
    #[error("there is no user {0}")]
    NoUser(String),
    #[error("the hostname is not UTF-8")]
    HostnameEncoding,
    #[error("a script that is not a file cannot be run again")]
    NoScriptFile,
    /// What was passed is not what the function takes.
    #[error("{0}")]
    Arguments(String),
    /// A script declares a command line that cannot be.
    #[error("{0}")]
    Declaration(String),
    /// The script has nothing left to do: its help was asked for, or its arguments are wrong.
    #[error("{0}")]
    CommandLineStopped(u8),
}

impl Error {
    /// For `map_err` on what was done with `path`.
    pub fn path(path: impl AsRef<Path>) -> impl FnOnce(io::Error) -> Self {
        let path = path.as_ref().to_owned();
        move |source| Self::Path { path, source }
    }

    /// For `map_err` on asking the system about `what`.
    pub fn lookup(what: String) -> impl FnOnce(Errno) -> Self {
        move |source| Self::Lookup {
            what,
            source: source.into(),
        }
    }
}

impl From<Error> for MontyException {
    fn from(error: Error) -> Self {
        let exception = match &error {
            Error::Path { source, .. } => match source.kind() {
                ErrorKind::NotFound => ExcType::FileNotFoundError,
                ErrorKind::AlreadyExists => ExcType::FileExistsError,
                ErrorKind::PermissionDenied => ExcType::PermissionError,
                ErrorKind::IsADirectory => ExcType::IsADirectoryError,
                ErrorKind::NotADirectory => ExcType::NotADirectoryError,
                _ => ExcType::OSError,
            },
            Error::Descriptor(_)
            | Error::Password(_)
            | Error::Program { .. }
            | Error::SameFile { .. }
            | Error::RmtreeSymlink
            | Error::Lookup { .. }
            | Error::NoUser(_) => ExcType::OSError,
            Error::NoEntry(_) => ExcType::KeyError,
            Error::CpuCount => ExcType::NotImplementedError,
            Error::PathEncoding(_)
            | Error::TextEncoding(_)
            | Error::Mode(_)
            | Error::NoScriptFile
            | Error::VariableName(_)
            | Error::VariableValue(_)
            | Error::VariableEncoding(_)
            | Error::HostnameEncoding
            | Error::Declaration(_) => ExcType::ValueError,
            Error::Arguments(_) => ExcType::TypeError,
            Error::CommandLineStopped(_) => ExcType::SystemExit,
        };
        Self::new(exception, Some(error.to_string()))
    }
}

/// The error as Python words it: "[Errno 2] No such file or directory".
fn described(error: &io::Error) -> String {
    error.raw_os_error().map_or_else(
        || error.to_string(),
        |code| format!("[Errno {code}] {}", Errno::from_raw(code).desc()),
    )
}
