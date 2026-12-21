//! The environment of the script, which the programs it runs inherit, and the program that runs it.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

use crate::error::Error;

/// The name of an environment variable, which the operating system accepts.
struct Name<'a>(&'a str);

impl<'a> Name<'a> {
    fn parse(name: &'a str) -> Result<Self, Error> {
        if name.is_empty() || name.contains(['=', '\0']) {
            return Err(Error::VariableName(name.to_owned()));
        }
        Ok(Self(name))
    }
}

/// Environment variables, which the programs the script runs inherit.
#[export_module]
pub mod functions {
    use std::env::{self, VarError};

    use rhai::Map;

    use super::Name;
    use crate::error::Error;

    /// The path of the program that runs the script.
    #[rhai_fn(return_raw)]
    pub fn current_exe() -> Result<String, Box<EvalAltResult>> {
        let executable = env::current_exe().map_err(Error::Executable)?;
        Ok(executable
            .into_os_string()
            .into_string()
            .map_err(|executable| Error::PathEncoding(executable.into()))?)
    }

    /// The value, or () when it is not set.
    #[rhai_fn(return_raw)]
    pub fn get(name: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        match env::var(Name::parse(name)?.0) {
            Ok(value) => Ok(value.into()),
            Err(VarError::NotPresent) => Ok(Dynamic::UNIT),
            Err(VarError::NotUnicode(_)) => Err(Error::VariableEncoding(name.to_owned()).into()),
        }
    }

    #[rhai_fn(return_raw)]
    pub fn set(name: &str, value: &str) -> Result<(), Box<EvalAltResult>> {
        let name = Name::parse(name)?;
        if value.contains('\0') {
            return Err(Error::VariableValue(name.0.to_owned()).into());
        }
        // SAFETY: a script runs on one thread, and no module of a script starts another that
        // reads the environment.
        unsafe { env::set_var(name.0, value) };
        Ok(())
    }

    #[rhai_fn(return_raw)]
    pub fn remove(name: &str) -> Result<(), Box<EvalAltResult>> {
        let name = Name::parse(name)?;
        // SAFETY: as in `set`.
        unsafe { env::remove_var(name.0) };
        Ok(())
    }

    /// The variables of a dotenv file, such as /etc/os-release, which are not set.
    #[rhai_fn(return_raw)]
    pub fn read_file(path: &str) -> Result<Map, Box<EvalAltResult>> {
        let failed = |source| Error::EnvFile {
            path: path.into(),
            source,
        };
        let mut variables = Map::new();
        for variable in dotenvy::from_path_iter(path).map_err(failed)? {
            let (name, value) = variable.map_err(failed)?;
            variables.insert(name.into(), value.into());
        }
        Ok(variables)
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
