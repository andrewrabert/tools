//! Stress test the CPU like mprime's torture test, checking every result.

mod matrix;
mod memory;
mod topology;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Args, ValueEnum};
use rust_decimal::Decimal;
use signal_hook::consts::{SIGINT, SIGTERM};

use crate::tools::Tool;
use matrix::Matrices;
use topology::{Caches, Core};

const SYSFS_CPU: &str = "/sys/devices/system/cpu";
const MEMINFO: &str = "/proc/meminfo";
const STATUS_INTERVAL: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// Matrices a worker holds: a, b, its product, and the reference product.
const MATRIX_COUNT: usize = 4;
const VALUE_BYTES: usize = 8;
const MATRIX_STEP: usize = 16;
const MIN_MATRIX_SIZE: usize = 32;
const MAX_MATRIX_SIZE: usize = 2048;
/// Matrix sizes used when the system reports no cache sizes, as on many ARM boards.
const FALLBACK_SMALLEST: usize = 64;
const FALLBACK_SMALL: usize = 256;

const TEST_MENU: &str = "\
Choose a type of torture test to run.
  1 = Smallest (tests L1/L2 caches, high power/heat/CPU stress).
  2 = Small (tests L1/L2/L3 caches, maximum power/heat/CPU stress).
  3 = Large (stresses memory controller and RAM).
  4 = Blend (tests all of the above).
";

#[derive(Args)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct Cpustress {
    /// Torture test to run; asked for on a terminal, blend otherwise
    #[arg(value_enum)]
    test: Option<TortureTest>,

    /// Physical cores to torture test (default: all)
    #[arg(short, long, value_parser = clap::value_parser!(u32).range(1..))]
    cores: Option<u32>,

    /// One worker per physical core instead of one per logical CPU
    #[arg(long)]
    no_ht: bool,

    /// Stop after this long, like 90, 30m, or 2h (default: until interrupted)
    #[arg(short = 't', long, value_parser = parse_duration)]
    duration: Option<Duration>,

    /// Percent of available memory for large and blend, split across workers
    #[arg(short, long, default_value_t = 75, value_parser = clap::value_parser!(u8).range(1..=95))]
    memory: u8,

    /// Niceness to run at, so other programs stay responsive; 0 for normal priority
    #[arg(long, default_value_t = 10, allow_negative_numbers = true,
          value_parser = clap::value_parser!(i32).range(-20..=19))]
    nice: i32,
}

impl Tool for Cpustress {
    const ABOUT: &'static str =
        "Stress test the CPU like mprime's torture test, checking every result";

    fn run(self) -> ExitCode {
        match run(&self) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Error: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum TortureTest {
    /// L1/L2 caches, high power/heat/CPU stress
    #[value(alias = "1")]
    Smallest,
    /// L1/L2/L3 caches, maximum power/heat/CPU stress
    #[value(alias = "2")]
    Small,
    /// Memory controller and RAM
    #[value(alias = "3")]
    Large,
    /// All of the above
    #[value(alias = "4")]
    Blend,
}

impl TortureTest {
    fn from_menu(choice: &str) -> Option<Self> {
        match choice {
            "1" => Some(Self::Smallest),
            "2" => Some(Self::Small),
            "3" => Some(Self::Large),
            "4" => Some(Self::Blend),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Settings {
    cores: usize,
    hyperthreading: bool,
    test: TortureTest,
}

fn run(args: &Cpustress) -> Result<()> {
    let sysfs = Path::new(SYSFS_CPU);
    let cores = topology::read_cores(sysfs)?;
    let settings = if args.test.is_none() && io::stdin().is_terminal() {
        let stdin = io::stdin();
        prompt_settings(args, &cores, &mut stdin.lock(), &mut io::stdout())?
    } else {
        Settings {
            cores: args.cores.map_or(cores.len(), |count| count as usize),
            hyperthreading: !args.no_ht,
            test: args.test.unwrap_or(TortureTest::Blend),
        }
    };
    let cpus = select_cpus(&cores, settings.cores, settings.hyperthreading)?;
    let sizes = MatrixSizes::from_caches(topology::read_caches(sysfs, cpus[0])?);
    let (matrix_cpus, memory_cpus) = assign(settings.test, &cpus);
    let memory_words = if memory_cpus.is_empty() {
        0
    } else {
        let available = topology::read_mem_available(Path::new(MEMINFO))?;
        usize::try_from(
            available / 100 * u64::from(args.memory)
                / memory_cpus.len() as u64
                / VALUE_BYTES as u64,
        )
        .context("memory allocation exceeds the address space")?
    };
    let matrices = (!matrix_cpus.is_empty()).then(|| {
        Matrices::new(match settings.test {
            TortureTest::Small => sizes.small,
            _ => sizes.smallest,
        })
    });

    set_niceness(args.nice)?;
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&stop))
            .context("installing the signal handlers")?;
    }

    let core_of: HashMap<u32, usize> = cores
        .iter()
        .enumerate()
        .flat_map(|(index, core)| core.cpus.iter().map(move |&cpu| (cpu, index)))
        .collect();
    let workers: Vec<Worker> = matrix_cpus
        .iter()
        .filter_map(|&cpu| {
            Some(Worker::new(
                cpu,
                core_of[&cpu],
                Work::Matrix(matrices.as_ref()?),
            ))
        })
        .chain(memory_cpus.iter().map(|&cpu| {
            Worker::new(
                cpu,
                core_of[&cpu],
                Work::Memory {
                    words: memory_words,
                },
            )
        }))
        .collect();

    eprintln!(
        "{}",
        describe(
            settings.test,
            &cpus,
            matrices.as_ref(),
            &workers,
            memory_words
        )
    );
    let started = Instant::now();
    let deadline = args.duration.map(|duration| started + duration);
    thread::scope(|scope| {
        for worker in &workers {
            let stop = &*stop;
            scope.spawn(move || worker.run(stop));
        }
        monitor(&workers, &stop, started, deadline, matrices.as_ref());
    });

    let failed = workers
        .iter()
        .filter(|worker| worker.failed.load(Ordering::Relaxed))
        .count();
    eprintln!(
        "Stopped after {}: {failed} of {} workers failed",
        format_duration(started.elapsed()),
        workers.len()
    );
    if failed > 0 {
        bail!("{failed} workers failed");
    }
    Ok(())
}

fn describe(
    test: TortureTest,
    cpus: &[u32],
    matrices: Option<&Matrices>,
    workers: &[Worker],
    memory_words: usize,
) -> String {
    let mut parts = Vec::new();
    let matrix_workers = workers
        .iter()
        .filter(|worker| matches!(worker.work, Work::Matrix(_)))
        .count();
    if let Some(matrices) = matrices {
        let n = matrices.size();
        parts.push(format!("{matrix_workers} multiplying {n}x{n} matrices"));
    }
    let memory_workers = workers.len() - matrix_workers;
    if memory_workers > 0 {
        let mib = (memory_words * VALUE_BYTES) >> 20;
        parts.push(format!("{memory_workers} testing {mib} MiB of memory each"));
    }
    let name = test
        .to_possible_value()
        .map_or_default(|value| value.get_name().to_owned());
    format!(
        "Torture test {name} on {} CPUs: {}. Ctrl-C to stop.",
        cpus.len(),
        parts.join(", ")
    )
}

enum Work<'a> {
    Matrix(&'a Matrices),
    Memory { words: usize },
}

struct Worker<'a> {
    cpu: u32,
    core: usize,
    work: Work<'a>,
    done: AtomicU64,
    failed: AtomicBool,
    finished: AtomicBool,
}

impl<'a> Worker<'a> {
    const fn new(cpu: u32, core: usize, work: Work<'a>) -> Self {
        Self {
            cpu,
            core,
            work,
            done: AtomicU64::new(0),
            failed: AtomicBool::new(false),
            finished: AtomicBool::new(false),
        }
    }

    fn run(&self, stop: &AtomicBool) {
        let result = pin(self.cpu).and_then(|()| match self.work {
            Work::Matrix(matrices) => matrix::run(matrices, stop, &self.done),
            Work::Memory { words } => memory::run(words, stop, &self.done),
        });
        if let Err(error) = result {
            eprintln!("FAILED: cpu {} (core {}): {error:#}", self.cpu, self.core);
            self.failed.store(true, Ordering::Relaxed);
        }
        self.finished.store(true, Ordering::Relaxed);
    }
}

fn pin(cpu: u32) -> Result<()> {
    let mut set = rustix::thread::CpuSet::new();
    set.set(cpu as usize);
    rustix::thread::sched_setaffinity(None, &set).with_context(|| format!("pinning to cpu {cpu}"))
}

fn monitor(
    workers: &[Worker],
    stop: &AtomicBool,
    started: Instant,
    deadline: Option<Instant>,
    matrices: Option<&Matrices>,
) {
    let totals = || {
        let mut totals = (0_u64, 0_u64);
        for worker in workers {
            let done = worker.done.load(Ordering::Relaxed);
            match worker.work {
                Work::Matrix(_) => totals.0 += done,
                Work::Memory { .. } => totals.1 += done,
            }
        }
        totals
    };
    let flops = Decimal::from(matrices.map_or(0, Matrices::flops));
    let mut last = (started, totals());
    loop {
        thread::sleep(POLL_INTERVAL);
        let now = Instant::now();
        if deadline.is_some_and(|deadline| now >= deadline)
            || workers
                .iter()
                .all(|worker| worker.finished.load(Ordering::Relaxed))
        {
            stop.store(true, Ordering::Relaxed);
        }
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if now - last.0 >= STATUS_INTERVAL {
            let (products, bytes) = totals();
            let elapsed = now - last.0;
            let seconds = Decimal::from(elapsed.as_secs())
                + Decimal::new(i64::from(elapsed.subsec_nanos()), 9);
            let mut line = format!("{:>9}", format_duration(now - started));
            if matrices.is_some() {
                let rate = Decimal::from(products - last.1.0) * flops
                    / seconds
                    / Decimal::from(1_000_000_000);
                write!(line, "  {:>8.1} GFLOP/s", rate.round_dp(1)).expect("writing to a string");
            }
            if bytes > 0 || last.1.1 > 0 {
                let rate = Decimal::from(bytes - last.1.1) / seconds / Decimal::from(1_000_000_000);
                write!(line, "  {:>6.1} GB/s memory", rate.round_dp(1))
                    .expect("writing to a string");
            }
            let failed = workers
                .iter()
                .filter(|worker| worker.failed.load(Ordering::Relaxed))
                .count();
            write!(line, "  {failed} failed").expect("writing to a string");
            eprintln!("{line}");
            last = (now, (products, bytes));
        }
    }
}

fn assign(test: TortureTest, cpus: &[u32]) -> (Vec<u32>, Vec<u32>) {
    match test {
        TortureTest::Smallest | TortureTest::Small => (cpus.to_vec(), Vec::new()),
        TortureTest::Large => (Vec::new(), cpus.to_vec()),
        TortureTest::Blend if cpus.len() == 1 => (cpus.to_vec(), cpus.to_vec()),
        TortureTest::Blend => {
            let (matrix, memory): (Vec<_>, Vec<_>) = cpus
                .iter()
                .enumerate()
                .partition(|(index, _)| index % 2 == 0);
            (
                matrix.into_iter().map(|(_, &cpu)| cpu).collect(),
                memory.into_iter().map(|(_, &cpu)| cpu).collect(),
            )
        }
    }
}

fn set_niceness(nice: i32) -> Result<()> {
    rustix::process::setpriority_process(None, nice).with_context(|| {
        let current = rustix::process::getpriority_process(None)
            .map_or_else(|_| "?".to_owned(), |current| current.to_string());
        format!("setting niceness from {current} to {nice}")
    })
}

fn parse_duration(text: &str) -> Result<Duration, String> {
    let digits = text.trim_end_matches(['s', 'm', 'h', 'd']);
    let unit = match &text[digits.len()..] {
        "" | "s" => 1,
        "m" => 60,
        "h" => 60 * 60,
        "d" => 24 * 60 * 60,
        _ => 0,
    };
    match digits.parse::<u64>() {
        Ok(number) if unit > 0 && number > 0 => Ok(Duration::from_secs(number * unit)),
        _ => Err(format!(
            "expected a number with an optional s/m/h/d suffix, like 30m, got {text:?}"
        )),
    }
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (hours, minutes) {
        (0, 0) => format!("{seconds}s"),
        (0, _) => format!("{minutes}m{seconds:02}s"),
        _ => format!("{hours}h{minutes:02}m{seconds:02}s"),
    }
}

fn prompt_settings(
    args: &Cpustress,
    cores: &[Core],
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<Settings> {
    let total = cores.len();
    let cores_wanted = match args.cores {
        Some(count) => count as usize,
        None => ask(
            input,
            output,
            "Number of cores to torture test",
            &total.to_string(),
            |text| {
                text.parse::<usize>()
                    .ok()
                    .filter(|count| (1..=total).contains(count))
                    .ok_or_else(|| format!("enter a number from 1 to {total}"))
            },
        )?,
    };
    let has_smt = cores.iter().any(|core| core.cpus.len() > 1);
    let hyperthreading = if args.no_ht {
        false
    } else if has_smt {
        ask(
            input,
            output,
            "Use hyperthreading (more stressful)",
            "Y",
            |text| match text.to_ascii_lowercase().as_str() {
                "y" | "yes" => Ok(true),
                "n" | "no" => Ok(false),
                _ => Err("enter Y or N".to_owned()),
            },
        )?
    } else {
        true
    };
    write!(output, "{TEST_MENU}")?;
    let test = ask(input, output, "Your choice", "4", |text| {
        TortureTest::from_menu(text).ok_or_else(|| "enter 1, 2, 3, or 4".to_owned())
    })?;
    Ok(Settings {
        cores: cores_wanted,
        hyperthreading,
        test,
    })
}

fn ask<T>(
    input: &mut impl BufRead,
    output: &mut impl Write,
    prompt: &str,
    default: &str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<T> {
    loop {
        write!(output, "{prompt} ({default}): ")?;
        output.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line).context("reading an answer")? == 0 {
            bail!("no answer given");
        }
        let answer = match line.trim() {
            "" => default,
            answer => answer,
        };
        match parse(answer) {
            Ok(value) => return Ok(value),
            Err(hint) => eprintln!("{hint}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MatrixSizes {
    smallest: usize,
    small: usize,
}

impl MatrixSizes {
    fn from_caches(caches: Caches) -> Self {
        let Some(l2) = caches.l2_per_thread else {
            return Self {
                smallest: FALLBACK_SMALLEST,
                small: FALLBACK_SMALL,
            };
        };
        let smallest = matrix_size(l2);
        let small = matrix_size(caches.l3_per_thread.unwrap_or(l2))
            .max(smallest * 2)
            .min(MAX_MATRIX_SIZE);
        Self { smallest, small }
    }
}

const fn matrix_size(budget: u64) -> usize {
    let mut size = MIN_MATRIX_SIZE;
    while size + MATRIX_STEP <= MAX_MATRIX_SIZE
        && (MATRIX_COUNT * VALUE_BYTES * (size + MATRIX_STEP).pow(2)) as u64 <= budget
    {
        size += MATRIX_STEP;
    }
    size
}

fn select_cpus(cores: &[Core], count: usize, hyperthreading: bool) -> Result<Vec<u32>> {
    if !(1..=cores.len()).contains(&count) {
        bail!("--cores must be between 1 and {}, got {count}", cores.len());
    }
    let selected = &cores[..count];
    Ok(if hyperthreading {
        selected
            .iter()
            .flat_map(|core| core.cpus.iter().copied())
            .collect()
    } else {
        selected.iter().map(|core| core.cpus[0]).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::io::Cursor;

    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        cpustress: Cpustress,
    }

    fn try_parse(args: &[&str]) -> Result<Cpustress, clap::Error> {
        Cli::try_parse_from(std::iter::once("cpustress").chain(args.iter().copied()))
            .map(|cli| cli.cpustress)
    }

    fn parse(args: &[&str]) -> Cpustress {
        try_parse(args).unwrap()
    }

    fn sizes(smallest: usize, small: usize) -> MatrixSizes {
        MatrixSizes { smallest, small }
    }

    #[test]
    fn sizes_matrices_from_caches() {
        let zen5 = Caches {
            l2_per_thread: Some(512 << 10),
            l3_per_thread: Some(2 << 20),
        };
        assert_eq!(MatrixSizes::from_caches(zen5), sizes(128, 256));
        let haswell = Caches {
            l2_per_thread: Some(128 << 10),
            l3_per_thread: Some(1 << 20),
        };
        assert_eq!(MatrixSizes::from_caches(haswell), sizes(64, 176));
        let no_l3 = Caches {
            l2_per_thread: Some(512 << 10),
            l3_per_thread: None,
        };
        assert_eq!(MatrixSizes::from_caches(no_l3), sizes(128, 256));
        assert_eq!(
            MatrixSizes::from_caches(Caches::default()),
            sizes(FALLBACK_SMALLEST, FALLBACK_SMALL)
        );
        assert_eq!(matrix_size(0), MIN_MATRIX_SIZE);
        assert_eq!(matrix_size(u64::MAX), MAX_MATRIX_SIZE);
    }

    #[test]
    fn selects_cpus() {
        let cores = [
            Core { cpus: vec![0, 1] },
            Core { cpus: vec![2, 3] },
            Core { cpus: vec![4, 5] },
        ];
        assert_eq!(select_cpus(&cores, 2, true).unwrap(), [0, 1, 2, 3]);
        assert_eq!(select_cpus(&cores, 3, false).unwrap(), [0, 2, 4]);
        assert!(select_cpus(&cores, 0, true).is_err());
        assert!(select_cpus(&cores, 4, true).is_err());
    }

    #[test]
    fn assigns_workers_for_each_test() {
        let cpus = [0, 1, 2, 3];
        assert_eq!(
            assign(TortureTest::Smallest, &cpus),
            (cpus.to_vec(), vec![])
        );
        assert_eq!(assign(TortureTest::Small, &cpus), (cpus.to_vec(), vec![]));
        assert_eq!(assign(TortureTest::Large, &cpus), (vec![], cpus.to_vec()));
        assert_eq!(assign(TortureTest::Blend, &cpus), (vec![0, 2], vec![1, 3]));
        assert_eq!(assign(TortureTest::Blend, &[5]), (vec![5], vec![5]));
    }

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("90"), Ok(Duration::from_secs(90)));
        assert_eq!(parse_duration("45s"), Ok(Duration::from_secs(45)));
        assert_eq!(parse_duration("30m"), Ok(Duration::from_mins(30)));
        assert_eq!(parse_duration("2h"), Ok(Duration::from_secs(7200)));
        assert_eq!(parse_duration("1d"), Ok(Duration::from_hours(24)));
        for bad in ["", "m", "0", "1x", "1hm", "-5"] {
            assert!(parse_duration(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(Duration::from_secs(7)), "7s");
        assert_eq!(format_duration(Duration::from_secs(125)), "2m05s");
        assert_eq!(format_duration(Duration::from_secs(3723)), "1h02m03s");
    }

    #[test]
    fn parses_arguments() {
        let args = parse(&["2", "-c", "4", "--no-ht", "-t", "1h", "--nice", "-5"]);
        assert_eq!(args.test, Some(TortureTest::Small));
        assert_eq!(args.cores, Some(4));
        assert!(args.no_ht);
        assert_eq!(args.duration, Some(Duration::from_secs(3600)));
        assert_eq!(args.nice, -5);
        assert_eq!(parse(&["blend"]).test, Some(TortureTest::Blend));
        let defaults = parse(&[]);
        assert_eq!(
            (defaults.test, defaults.memory, defaults.nice),
            (None, 75, 10)
        );
        for bad in [
            &["9"][..],
            &["-c", "0"],
            &["--nice", "20"],
            &["-m", "96"],
            &["-t", "1x"],
        ] {
            assert!(try_parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn describes_the_run() {
        let matrices = Matrices::new(32);
        let workers = [
            Worker::new(0, 0, Work::Matrix(&matrices)),
            Worker::new(1, 0, Work::Memory { words: 4 << 20 }),
        ];
        assert_eq!(
            describe(
                TortureTest::Blend,
                &[0, 1],
                Some(&matrices),
                &workers,
                4 << 20
            ),
            "Torture test blend on 2 CPUs: 1 multiplying 32x32 matrices, \
             1 testing 32 MiB of memory each. Ctrl-C to stop."
        );
    }

    fn prompted(args: &[&str], cores: &[Core], answers: &str) -> (Result<Settings>, String) {
        let mut output = Vec::new();
        let result = prompt_settings(&parse(args), cores, &mut Cursor::new(answers), &mut output);
        (result, String::from_utf8(output).unwrap())
    }

    fn smt_cores(count: u32) -> Vec<Core> {
        (0..count)
            .map(|core| Core {
                cpus: vec![core * 2, core * 2 + 1],
            })
            .collect()
    }

    #[test]
    fn prompts_like_mprime() {
        let (settings, output) = prompted(&[], &smt_cores(16), "\nn\n2\n");
        assert_eq!(
            settings.unwrap(),
            Settings {
                cores: 16,
                hyperthreading: false,
                test: TortureTest::Small
            }
        );
        assert!(output.starts_with(
            "Number of cores to torture test (16): Use hyperthreading (more stressful) (Y): \
             Choose a type of torture test to run.\n"
        ));
        assert!(output.ends_with("Your choice (4): "));
    }

    #[test]
    fn prompts_again_after_a_bad_answer() {
        let (settings, output) = prompted(&[], &smt_cores(4), "abc\n9\n3\nmaybe\ny\n5\n\n");
        assert_eq!(
            settings.unwrap(),
            Settings {
                cores: 3,
                hyperthreading: true,
                test: TortureTest::Blend
            }
        );
        assert_eq!(output.matches("Number of cores").count(), 3);
        assert_eq!(output.matches("Use hyperthreading").count(), 2);
        assert_eq!(output.matches("Your choice").count(), 2);
    }

    #[test]
    fn skips_prompts_given_as_arguments_or_without_smt() {
        let (settings, output) = prompted(&["-c", "2", "--no-ht"], &smt_cores(4), "1\n");
        assert_eq!(
            settings.unwrap(),
            Settings {
                cores: 2,
                hyperthreading: false,
                test: TortureTest::Smallest
            }
        );
        assert!(output.starts_with("Choose a type"));
        let single: Vec<Core> = (0..4).map(|cpu| Core { cpus: vec![cpu] }).collect();
        let (_, output) = prompted(&[], &single, "\n\n");
        assert!(!output.contains("hyperthreading"));
    }

    #[test]
    fn end_of_input_is_an_error() {
        let (settings, _) = prompted(&[], &smt_cores(4), "");
        assert_eq!(settings.unwrap_err().to_string(), "no answer given");
    }
}
