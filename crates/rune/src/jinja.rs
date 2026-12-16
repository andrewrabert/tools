//! Jinja templates.

use std::path::PathBuf;
use std::{env, fs};

use bertbox_core::jinja::{self, STRING_TEMPLATE};
use minijinja::Environment;
use minijinja::value::{Serde, ValueKind};
use rune::runtime::{Value, VmResult};
use rune::{Any, ContextError, Module, vm_panic};

use crate::error::Error;
use crate::sorted::{Dates, Sorted};

/// What a template is rendered with.
struct Data(minijinja::Value);

impl Data {
    fn new(value: Value) -> VmResult<Self> {
        let data = minijinja::Value::from(Serde(&Sorted {
            value,
            dates: Dates::Text,
        }));
        if data.kind() != ValueKind::Map {
            vm_panic!("a template is rendered with an object");
        }
        VmResult::Ok(Self(data))
    }
}

#[rune::function]
fn render(template: &str, data: Value) -> VmResult<Result<String, Error>> {
    let data = rune::vm_try!(Data::new(data));
    VmResult::Ok(render_string(template, data))
}

fn render_string(template: &str, data: Data) -> Result<String, Error> {
    let directory = env::current_dir().map_err(Error::path("locating", "."))?;
    Ok(jinja::environment(directory)?.render_named_str(STRING_TEMPLATE, template, data.0)?)
}

/// The templates of a directory.
#[derive(Any)]
#[rune(item = ::jinja)]
struct Templates {
    directory: PathBuf,
    environment: Environment<'static>,
}

impl Templates {
    #[rune::function(keep, path = Self::new)]
    fn new(directory: &str) -> Result<Self, Error> {
        let directory = fs::canonicalize(directory).map_err(Error::path("opening", directory))?;
        Ok(Self {
            environment: jinja::environment(directory.clone())?,
            directory,
        })
    }

    #[rune::function(keep)]
    fn render(&self, name: &str, data: Value) -> VmResult<Result<String, Error>> {
        let data = rune::vm_try!(Data::new(data));
        VmResult::Ok(self.render_file(name, data))
    }

    fn render_file(&self, name: &str, data: Data) -> Result<String, Error> {
        let path = crate::path::text(self.directory.join(name))?;
        Ok(self.environment.get_template(&path)?.render(data.0)?)
    }
}

/// Jinja templates.
#[rune::module(::jinja)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(render)?;
    module.ty::<Templates>()?;
    module.function_meta(Templates::new__meta)?;
    module.function_meta(Templates::render__meta)?;
    Ok(module)
}
