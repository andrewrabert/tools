use std::fmt;
use std::io;
use std::num::NonZeroUsize;
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread;

#[derive(Debug)]
pub enum Error {
    CountCpus(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CountCpus(_) => f.write_str("counting cpus"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CountCpus(source) => Some(source),
        }
    }
}

/// # Errors
/// Returns an error if `num_procs` is zero and the available parallelism cannot be counted.
pub fn jobs(num_procs: usize) -> Result<NonZeroUsize, Error> {
    NonZeroUsize::new(num_procs).map_or_else(
        || thread::available_parallelism().map_err(Error::CountCpus),
        Ok,
    )
}

/// # Errors
/// Returns the first error `completed` returns.
pub fn run<J, T, E>(
    jobs: Vec<J>,
    workers: NonZeroUsize,
    work: impl Fn(&J) -> T + Sync,
    mut completed: impl FnMut(J, T) -> Result<(), E>,
) -> Result<(), E>
where
    J: Send,
    T: Send,
{
    let queue = Mutex::new(jobs.into_iter());
    thread::scope(|scope| {
        let (sender, receiver) = mpsc::channel();
        for _ in 0..workers.get() {
            let sender = sender.clone();
            let (queue, work) = (&queue, &work);
            scope.spawn(move || {
                loop {
                    let next = queue.lock().unwrap_or_else(PoisonError::into_inner).next();
                    let Some(job) = next else { break };
                    let result = work(&job);
                    if sender.send((job, result)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);

        for (job, result) in receiver {
            completed(job, result)?;
        }
        Ok(())
    })
}
