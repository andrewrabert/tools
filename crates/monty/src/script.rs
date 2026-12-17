//! Running a script.

use std::collections::{BTreeMap, HashMap};
use std::panic::resume_unwind;
use std::path::PathBuf;
use std::{io, thread};

use monty::{FunctionCall, MontyRun, OsCall, ResolveFutures, RunProgress};
use monty_types::{
    CompileOptions, ExcType, ExtFunctionResult, ImportArgs, ModuleRead, MontyException,
    MontyObject, NameLookupResult, OsFunctionCall, OsPolicy, PrintWriter, ResourceTracker,
    SleepMode, find_module_file,
};
use tokio::runtime::Runtime;
use tokio::task::JoinSet;

use crate::error::Error;
use crate::filesystem::{self, read_text};
use crate::machine::{Environment, Machine};
use crate::printed::Printed;
use crate::{bertbox, stdlib};

/// Python code that may do to the machine what the user may.
pub struct Script {
    /// What tracebacks call it.
    pub name: String,
    pub code: String,
    /// Where the modules it imports are.
    pub directory: PathBuf,
    pub arguments: Vec<String>,
    /// What runs the script again, without its arguments, if it is a file.
    pub rerun: Option<Vec<String>>,
}

/// Why a script did not reach its end.
#[derive(Debug, thiserror::Error)]
pub enum Stopped {
    /// It raised `SystemExit`, or its command line was wrong or asked for help.
    #[error("exit code {0}")]
    Exit(u8),
    /// It raised `SystemExit` with something to say, which makes its exit code 1.
    #[error("{0}")]
    Message(String),
    #[error("{0}")]
    Exception(MontyException),
    #[error("starting the script")]
    Start(#[from] io::Error),
}

impl From<MontyException> for Stopped {
    fn from(exception: MontyException) -> Self {
        if exception.exc_type() != ExcType::SystemExit {
            return Self::Exception(exception);
        }
        exception.into_message().map_or(Self::Exit(0), |message| {
            message
                .parse()
                .map_or_else(|_| Self::Message(message), Self::Exit)
        })
    }
}

impl Script {
    /// Runs the script to its end, giving the value of its last expression.
    ///
    /// # Errors
    ///
    /// When it does not compile, raises an exception, or ends itself.
    pub fn run(self) -> Result<MontyObject, Stopped> {
        let mut python =
            MontyRun::new(self.code, &self.name, Vec::new(), CompileOptions::default())?
                .with_os_policy(OsPolicy {
                    sleep: SleepMode::CallHost,
                    ..OsPolicy::default()
                });
        let working_directory = std::env::current_dir()?;
        python.set_cwd(&working_directory.to_string_lossy());
        let mut host = Host {
            machine: Machine {
                arguments: self.arguments,
                rerun: self.rerun,
                environment: Environment::inherited(),
                files: BTreeMap::new(),
            },
            programs: stdlib::Programs::default(),
            modules: self.directory,
            waits: Waits {
                tokio: tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?,
                running: JoinSet::new(),
                finished: HashMap::new(),
            },
        };
        let mut progress = python.start(
            Vec::new(),
            ResourceTracker::default(),
            PrintWriter::Callback(&mut Printed),
        )?;
        loop {
            progress = match progress {
                RunProgress::Complete(value) => return Ok(value),
                RunProgress::FunctionCall(call) => host.call(call),
                RunProgress::OsCall(call) => host.answer(call),
                RunProgress::ResolveFutures(awaited) => host.waits.resolve(awaited),
                RunProgress::NameLookup(lookup) => lookup.resume(
                    NameLookupResult::Undefined,
                    PrintWriter::Callback(&mut Printed),
                ),
            }?;
        }
    }
}

/// What a running script reaches the machine through.
struct Host {
    machine: Machine,
    programs: stdlib::Programs,
    /// The directory of the script.
    modules: PathBuf,
    waits: Waits,
}

impl Host {
    /// Does what a function of the `bertbox` module or the standard library does.
    fn call(&mut self, call: FunctionCall) -> Result<RunProgress, MontyException> {
        let name = call.function_name.as_str();
        let result = match name {
            stdlib::SPAWN => {
                let _tokio = self.waits.tokio.enter();
                self.programs
                    .spawn(&self.machine.environment, &call.args)
                    .map(ExtFunctionResult::Return)
            }
            stdlib::COMMUNICATE => self
                .programs
                .communicate(&call.args)
                .map(|completed| self.waits.start(call.call_id, completed)),
            _ => bertbox::call(&mut self.machine, name, &call.args)
                .or_else(|| stdlib::call(&mut self.machine, name, &call.args))
                .map_or_else(
                    || Ok(ExtFunctionResult::NotFound(name.to_owned())),
                    |result| result.map(ExtFunctionResult::Return),
                ),
        };
        call.resume(
            result.unwrap_or_else(|error| ExtFunctionResult::Error(error.into())),
            PrintWriter::Callback(&mut Printed),
        )
    }

    /// Answers what Python's own modules ask of the machine.
    fn answer(&mut self, call: OsCall) -> Result<RunProgress, MontyException> {
        let result = match &call.function_call {
            OsFunctionCall::Import(import) => self.import(import),
            OsFunctionCall::GetEnviron => self.environ().map(ExtFunctionResult::Return),
            OsFunctionCall::Getenv(variable) => {
                let value = self.machine.environment.get(&variable.key).map_or_else(
                    || Ok(variable.default.clone()),
                    |value| {
                        value
                            .to_str()
                            .map(MontyObject::string)
                            .ok_or_else(|| Error::VariableEncoding(variable.key.clone()))
                    },
                );
                value.map(ExtFunctionResult::Return)
            }
            OsFunctionCall::Sleep(duration) => {
                thread::sleep(*duration);
                Ok(ExtFunctionResult::Return(MontyObject::none()))
            }
            OsFunctionCall::AsyncSleep(duration) => {
                let duration = *duration;
                Ok(self.waits.start(call.call_id, async move {
                    tokio::time::sleep(duration).await;
                    Ok(MontyObject::none())
                }))
            }
            other => filesystem::answer(other).map_or_else(
                || Ok(other.no_handler_result()),
                |answer| answer.map(ExtFunctionResult::Return),
            ),
        };
        call.resume(
            result.unwrap_or_else(|error| ExtFunctionResult::Error(error.into())),
            PrintWriter::Callback(&mut Printed),
        )
    }

    fn import(&self, import: &ImportArgs) -> Result<ExtFunctionResult, Error> {
        if import.module == bertbox::NAME {
            return Ok(ExtFunctionResult::Return(bertbox::module()));
        }
        let mut import = import.clone();
        if !import.module.contains('.') {
            let directory = self
                .modules
                .to_str()
                .ok_or_else(|| Error::PathEncoding(self.modules.clone()))?;
            import.search_path = vec![directory.to_owned()];
        }
        let file = find_module_file(&import, |path| match read_text(path.as_ref()) {
            Ok(code) => ModuleRead::Text(code),
            Err(error) => ModuleRead::from_exception(error.into()),
        });
        Ok(file
            .or_else(|| stdlib::import(&import.module))
            .unwrap_or(ExtFunctionResult::NotFound(import.module)))
    }

    fn environ(&self) -> Result<MontyObject, Error> {
        let Environment(variables) = &self.machine.environment;
        let variables = variables
            .iter()
            .map(|(name, value)| {
                let text = |text: &std::ffi::OsStr| {
                    text.to_str()
                        .map(MontyObject::string)
                        .ok_or_else(|| Error::VariableEncoding(name.display().to_string()))
                };
                Ok((text(name)?, text(value)?))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(MontyObject::dict(variables))
    }
}

/// What a script has started and can wait for, each by the number of the call that started it.
struct Waits {
    running: JoinSet<(u32, Result<MontyObject, Error>)>,
    /// Finished, but not waited for yet.
    finished: HashMap<u32, Result<MontyObject, Error>>,
    tokio: Runtime,
}

impl Waits {
    fn start(
        &mut self,
        call: u32,
        task: impl Future<Output = Result<MontyObject, Error>> + Send + 'static,
    ) -> ExtFunctionResult {
        self.running
            .spawn_on(async move { (call, task.await) }, self.tokio.handle());
        ExtFunctionResult::Future(call)
    }

    /// Waits until something that the script waits for has finished.
    fn resolve(&mut self, awaited: ResolveFutures) -> Result<RunProgress, MontyException> {
        let results = loop {
            let results: Vec<_> = awaited
                .pending_call_ids()
                .iter()
                .filter_map(|call| Some((*call, self.finished.remove(call)?)))
                .collect();
            if !results.is_empty() {
                break results;
            }
            match self.tokio.block_on(self.running.join_next()) {
                Some(Ok((call, result))) => {
                    self.finished.insert(call, result);
                }
                Some(Err(error)) => resume_unwind(error.into_panic()),
                None => unreachable!("a script only waits for what it has started"),
            }
        };
        let results = results
            .into_iter()
            .map(|(call, result)| {
                let result = result.map_or_else(
                    |error| ExtFunctionResult::Error(error.into()),
                    ExtFunctionResult::Return,
                );
                (call, result)
            })
            .collect();
        awaited.resume(results, PrintWriter::Callback(&mut Printed))
    }
}
