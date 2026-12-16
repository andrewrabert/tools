//! The environment of the script, which the programs it runs inherit.

use std::env::{self, VarError};

use rune::runtime::{Object, Value};
use rune::{ContextError, Module};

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

#[rune::function]
fn get(name: &str) -> Result<Option<String>, Error> {
    match env::var(Name::parse(name)?.0) {
        Ok(value) => Ok(Some(value)),
        Err(VarError::NotPresent) => Ok(None),
        Err(VarError::NotUnicode(_)) => Err(Error::VariableEncoding(name.to_owned())),
    }
}

#[rune::function]
fn set(name: &str, value: &str) -> Result<(), Error> {
    let name = Name::parse(name)?;
    if value.contains('\0') {
        return Err(Error::VariableValue(name.0.to_owned()));
    }
    // SAFETY: a script runs on one thread, and the standard library locks the environment against
    // its own readers on others. What remains is C code reading it meanwhile, such as the resolver
    // during an http request.
    unsafe { env::set_var(name.0, value) };
    Ok(())
}

#[rune::function]
fn remove(name: &str) -> Result<(), Error> {
    let name = Name::parse(name)?;
    // SAFETY: as in `set`.
    unsafe { env::remove_var(name.0) };
    Ok(())
}

/// The variables of a dotenv file, which are not set.
#[rune::function]
fn read_file(path: &str) -> Result<Object, Error> {
    let failed = |source| Error::EnvFile {
        path: path.into(),
        source,
    };
    let mut variables = Object::new();
    for variable in dotenvy::from_path_iter(path).map_err(failed)? {
        let (name, value) = variable.map_err(failed)?;
        variables.insert(name.as_str().try_into()?, Value::try_from(value.as_str())?)?;
    }
    Ok(variables)
}

/// Environment variables.
#[rune::module(::env)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(get)?;
    module.function_meta(set)?;
    module.function_meta(remove)?;
    module.function_meta(read_file)?;
    Ok(module)
}
