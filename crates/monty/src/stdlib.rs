//! The modules of Python's standard library that Monty lacks, with Python's own API.

mod asyncio_subprocess;
mod getpass;
mod grp;
mod multiprocessing;
mod platform;
mod posix;
mod pwd;
mod shlex;
mod shutil;
mod socket;
mod tempfile;
mod uuid;

use monty_types::{CallArgs, ExtFunctionResult, ModuleFile, MontyObject, MontyUuid};

pub use self::asyncio_subprocess::{COMMUNICATE, Programs, SPAWN};
use crate::error::Error;
use crate::machine::Machine;

type Function = fn(&mut Machine, &CallArgs) -> Result<MontyObject, Error>;

/// The modules that are written in Rust.
const MODULES: [(&str, &[(&str, Function)]); 11] = [
    (
        "getpass",
        &[("getpass", getpass::getpass), ("getuser", getpass::getuser)],
    ),
    (
        "grp",
        &[
            #[cfg(not(target_os = "android"))]
            ("getgrall", grp::getgrall),
            ("getgrgid", grp::getgrgid),
            ("getgrnam", grp::getgrnam),
        ],
    ),
    (
        "multiprocessing",
        &[("cpu_count", multiprocessing::cpu_count)],
    ),
    ("platform", &[("system", platform::system)]),
    (
        "posix",
        &[
            ("close", posix::close),
            ("fsync", posix::fsync),
            ("getuid", posix::getuid),
            ("lseek", posix::lseek),
            ("read", posix::read),
            ("write", posix::write),
        ],
    ),
    (
        "pwd",
        &[("getpwnam", pwd::getpwnam), ("getpwuid", pwd::getpwuid)],
    ),
    ("shlex", &[("join", shlex::join), ("quote", shlex::quote)]),
    (
        "shutil",
        &[
            ("copyfile", shutil::copyfile),
            ("rmtree", shutil::rmtree),
            ("which", shutil::which),
        ],
    ),
    ("socket", &[("gethostname", socket::gethostname)]),
    (
        "_tempfile",
        &[
            ("mkdtemp", tempfile::mkdtemp),
            ("mkstemp", tempfile::mkstemp),
        ],
    ),
    ("_uuid", &[("uuid4", uuid::uuid4)]),
];

/// The modules that are written in Python, as they have classes.
const SOURCES: [(&str, &str); 5] = [
    (
        "asyncio_subprocess",
        include_str!("stdlib/asyncio_subprocess.py"),
    ),
    ("configparser", include_str!("stdlib/configparser.py")),
    ("io", include_str!("stdlib/io.py")),
    ("tempfile", include_str!("stdlib/tempfile.py")),
    ("uuid", include_str!("stdlib/uuid.py")),
];

/// What an import of `name` gives, unless it is not here.
pub fn import(name: &str) -> Option<ExtFunctionResult> {
    if let Some((_, source)) = SOURCES.iter().find(|(source, _)| *source == name) {
        return Some(ExtFunctionResult::ModuleFile(ModuleFile {
            path: format!("/montyx/{name}.py"),
            source: (*source).to_owned(),
        }));
    }
    if name == asyncio_subprocess::NAME {
        return Some(ExtFunctionResult::Return(asyncio_subprocess::module()));
    }
    let ((_, functions), id) = MODULES
        .iter()
        .zip(100..)
        .find(|((module, _), _)| *module == name)?;
    Some(ExtFunctionResult::Return(MontyObject::module(
        name,
        MontyUuid::from_u128(id),
        functions.iter().map(|(function, _)| {
            (
                MontyObject::string(*function),
                MontyObject::function(format!("{name}.{function}"), None),
            )
        }),
    )))
}

/// Calls the function that `name` is, such as `shutil.which`, unless it is not here.
pub fn call(
    machine: &mut Machine,
    name: &str,
    arguments: &CallArgs,
) -> Option<Result<MontyObject, Error>> {
    let (module, function) = name.split_once('.')?;
    let (_, functions) = MODULES.iter().find(|(name, _)| *name == module)?;
    let (_, function) = functions.iter().find(|(name, _)| *name == function)?;
    Some(function(machine, arguments))
}
