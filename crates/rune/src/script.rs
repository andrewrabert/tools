//! Scripts, and loading one from another.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use rune::alloc::clone::TryClone;
use rune::ast::Spanned;
use rune::compile::{self, FileSourceLoader, SourceLoader};
use rune::runtime::{Function, VmError};
use rune::termcolor::Buffer;
use rune::{
    Any, ContextError, Diagnostics, Item, Module, Options, Source, SourceId, Sources, Unit, Vm,
};

use crate::Printing;
use crate::error::Error;

/// The script that was started, and those it loaded.
#[derive(Clone, Default)]
pub struct Scripts {
    /// The file of the script that was started.
    started: Arc<OnceLock<PathBuf>>,
    /// The sources of every script compiled so far, for an error to show the lines it passed through.
    compiled: Arc<Mutex<Vec<Source>>>,
}

/// Finds a script's `mod` files next to it, or else in a directory of modules.
struct WithModules<'a> {
    modules: &'a Path,
}

impl SourceLoader for WithModules<'_> {
    fn load(&mut self, root: &Path, item: &Item, span: &dyn Spanned) -> compile::Result<Source> {
        let mut files = FileSourceLoader::new();
        files.load(root, item, span).or_else(|error| {
            // A root is a file, whose directory is searched.
            files
                .load(&self.modules.join("mod.rn"), item, span)
                .map_err(|_| error)
        })
    }
}

/// Why a script does not compile, with the lines that are wrong.
#[derive(Debug, thiserror::Error)]
pub enum CompileError {
    #[error("{error}\n{report}")]
    Code {
        error: rune::BuildError,
        report: String,
    },
    #[error(transparent)]
    Emit(#[from] rune::diagnostics::EmitError),
    #[error(transparent)]
    Memory(#[from] rune::alloc::Error),
}

impl Scripts {
    /// Compiles the script to start.
    ///
    /// # Errors
    ///
    /// When the code is wrong.
    pub fn compile(
        &self,
        context: &rune::Context,
        source: Source,
        options: &Options,
    ) -> Result<Unit, CompileError> {
        if let Some(path) = source
            .path()
            .and_then(|path| std::path::absolute(path).ok())
        {
            self.started.get_or_init(|| path);
        }
        self.build(context, source, options, &mut FileSourceLoader::new())
    }

    fn build(
        &self,
        context: &rune::Context,
        source: Source,
        options: &Options,
        loader: &mut dyn SourceLoader,
    ) -> Result<Unit, CompileError> {
        let mut compiled = self.compiled.lock().unwrap_or_else(PoisonError::into_inner);
        // A unit knows its sources by their number, so one before them keeps each number unique.
        let mut sources = Sources::new();
        for _ in compiled.iter() {
            sources.insert(Source::memory("")?)?;
        }
        sources.insert(source)?;
        let mut diagnostics = Diagnostics::without_warnings();
        let built = rune::prepare(&mut sources)
            .with_context(context)
            .with_options(options)
            .with_diagnostics(&mut diagnostics)
            .with_source_loader(loader)
            .build();
        match built {
            Ok(unit) => {
                while let Some(source) = SourceId::try_from(compiled.len())
                    .ok()
                    .and_then(|id| sources.get(id))
                {
                    compiled.push(source.try_clone()?);
                }
                drop(compiled);
                Ok(unit)
            }
            Err(error) => {
                let mut report = Buffer::ansi();
                diagnostics.emit(&mut report, &sources)?;
                Err(CompileError::Code {
                    error,
                    report: String::from_utf8_lossy(report.as_slice()).into_owned(),
                })
            }
        }
    }

    /// The lines of each script that `error` passed through.
    ///
    /// # Errors
    ///
    /// When the lines cannot be shown.
    pub fn report(&self, error: &VmError) -> Result<String, rune::diagnostics::EmitError> {
        let mut sources = Sources::new();
        for source in self
            .compiled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
        {
            sources.insert(source.try_clone()?)?;
        }
        let mut report = Buffer::ansi();
        error.emit(&mut report, &sources)?;
        Ok(String::from_utf8_lossy(report.as_slice()).into_owned())
    }

    fn load(&self, path: &str, loader: &mut dyn SourceLoader) -> Result<Script, Error> {
        let code = std::fs::read_to_string(path).map_err(Error::path("reading", path))?;
        let failed = |error: CompileError| Error::Compile {
            path: path.to_owned(),
            report: anstream::adapter::strip_str(&error.to_string()).to_string(),
        };
        let context = crate::context(self, Printing::Stdout).map_err(Error::Context)?;
        // The path is where the script's own `mod` files are looked up.
        let source = Source::with_path(path, code, Path::new(path))?;
        let unit = self
            .build(&context, source, &Options::default(), loader)
            .map_err(failed)?;
        Ok(Script {
            path: path.to_owned(),
            vm: Vm::new(Arc::new(context.runtime()?), Arc::new(unit)),
        })
    }
}

/// A compiled script.
#[derive(Any)]
#[rune(item = ::script)]
struct Script {
    path: String,
    vm: Vm,
}

impl Script {
    #[rune::function(keep)]
    fn function(&self, name: &str) -> Result<Function, Error> {
        self.vm
            .lookup_function([name])
            .map_err(|_| Error::NoFunction {
                path: self.path.clone(),
                name: name.to_owned(),
            })
    }
}

/// Other scripts.
#[rune::module(::script)]
pub fn module(scripts: &Scripts) -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    let started = Arc::clone(&scripts.started);
    module
        .function("path", move || -> Result<String, Error> {
            let path = started.get().ok_or(Error::NotStartedFromFile)?;
            path.to_str()
                .map(ToOwned::to_owned)
                .ok_or_else(|| Error::PathEncoding(path.clone()))
        })
        .build()?;
    let loading = scripts.clone();
    module
        .function("load", move |path: &str| {
            loading.load(path, &mut FileSourceLoader::new())
        })
        .build()?;
    let loading = scripts.clone();
    module
        .function("load_with_modules", move |path: &str, modules: &str| {
            let modules = Path::new(modules);
            loading.load(path, &mut WithModules { modules })
        })
        .build()?;
    module.ty::<Script>()?;
    module.function_meta(Script::function__meta)?;
    Ok(module)
}
