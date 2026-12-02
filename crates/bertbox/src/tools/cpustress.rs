//! Stress test the CPU with stress-ng, using mprime-style torture test presets.

use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};

use anyhow::{Context, Result, bail};
use clap::{Args, ValueEnum};

use crate::tools::Tool;
use crate::which;

#[cfg(any(target_os = "linux", target_os = "android"))]
const SYSFS_CPU: &str = "/sys/devices/system/cpu";
const STRESS_NG: &str = "stress-ng";
/// Matrices a verifying matrix worker holds: a, b, the result, and its recomputation.
const MATRIX_COUNT: u64 = 4;
const FLOAT_BYTES: u64 = 4;
const MIN_MATRIX_SIZE: u64 = 16;
const MAX_MATRIX_SIZE: u64 = 8192;
/// Matrix sizes used when the system reports no cache sizes, as on many ARM boards.
const FALLBACK_SMALLEST: u64 = 128;
const FALLBACK_SMALL: u64 = 256;

const TEST_MENU: &str = "\
Choose a type of torture test to run.
  1 = Smallest (tests L1/L2 caches, high power/heat/CPU stress).
  2 = Small (tests L1/L2/L3 caches, maximum power/heat/CPU stress).
  3 = Large (stresses memory controller and RAM).
  4 = Blend (tests all of the above).
";

#[derive(Args)]
#[command(about = "Stress test the CPU with stress-ng, using mprime-style presets")]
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
    duration: Option<String>,

    /// Percent of available memory for large and blend, split across workers
    #[arg(short, long, default_value_t = 75, value_parser = clap::value_parser!(u8).range(1..=95))]
    memory: u8,

    /// Niceness to run at, so other programs stay responsive; 0 for normal priority
    #[arg(long, default_value_t = 10, allow_negative_numbers = true,
          value_parser = clap::value_parser!(i32).range(-20..=19))]
    nice: i32,

    /// Print the stress-ng command instead of running it
    #[arg(short = 'n', long)]
    dry_run: bool,

    /// Arguments passed on to stress-ng, after --
    #[arg(last = true, value_name = "STRESS_NG_ARGS")]
    extra: Vec<OsString>,
}

impl Tool for Cpustress {
    fn run(self) -> ExitCode {
        match run(self) {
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

fn run(args: Cpustress) -> Result<()> {
    let (cores, caches_of) = read_topology()?;
    let settings = if args.test.is_none() && io::stdin().is_terminal() {
        let stdin = io::stdin();
        prompt_settings(&args, &cores, &mut stdin.lock(), &mut io::stdout())?
    } else {
        Settings {
            cores: args.cores.map_or(cores.len(), |count| count as usize),
            hyperthreading: !args.no_ht,
            test: args.test.unwrap_or(TortureTest::Blend),
        }
    };
    let cpus = select_cpus(&cores, settings.cores, settings.hyperthreading)?;
    let sizes = MatrixSizes::from_caches(caches_of(cpus[0])?);
    let command = build_command(&Plan {
        test: settings.test,
        cpus: &cpus,
        sizes,
        memory: args.memory,
        duration: args.duration.as_deref(),
        platform: PLATFORM,
    });

    let mut shown = command.join(" ");
    for arg in &args.extra {
        shown.push(' ');
        shown.push_str(&arg.to_string_lossy());
    }
    eprintln!("{shown}");
    if args.dry_run {
        return Ok(());
    }

    let Some(stress_ng) = which::first(STRESS_NG) else {
        bail!(
            "{STRESS_NG} not found; install it with: {}",
            PLATFORM.install_hint
        );
    };
    set_niceness(args.nice)?;
    let error = Command::new(stress_ng)
        .args(&command[1..])
        .args(&args.extra)
        .exec();
    Err(error).context("running stress-ng")
}

fn set_niceness(nice: i32) -> Result<()> {
    rustix::process::setpriority_process(None, nice).with_context(|| {
        let current = rustix::process::getpriority_process(None)
            .map_or_else(|_| "?".to_owned(), |current| current.to_string());
        format!("setting niceness from {current} to {nice}")
    })
}

fn parse_duration(text: &str) -> Result<String, String> {
    let digits = text.trim_end_matches(['s', 'm', 'h', 'd', 'y']);
    let suffix = &text[digits.len()..];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) || suffix.len() > 1 {
        return Err(format!(
            "expected a number with an optional s/m/h/d/y suffix, like 30m, got {text:?}"
        ));
    }
    Ok(text.to_owned())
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

#[derive(Debug, PartialEq, Eq)]
struct Core {
    cpus: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Caches {
    l2_per_thread: Option<u64>,
    l3_per_thread: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MatrixSizes {
    smallest: u64,
    small: u64,
}

impl MatrixSizes {
    fn from_caches(caches: Caches) -> Self {
        let Some(l2) = caches.l2_per_thread else {
            return Self {
                smallest: FALLBACK_SMALLEST,
                small: FALLBACK_SMALL,
            };
        };
        let smallest = matrix_size(l2 / 2);
        let small = matrix_size(caches.l3_per_thread.unwrap_or(l2)).max(smallest * 2);
        Self { smallest, small }
    }
}

fn matrix_size(budget: u64) -> u64 {
    let mut size = MIN_MATRIX_SIZE;
    while size * 2 <= MAX_MATRIX_SIZE && MATRIX_COUNT * FLOAT_BYTES * (size * 2).pow(2) <= budget {
        size *= 2;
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

struct Plan<'a> {
    test: TortureTest,
    cpus: &'a [u32],
    sizes: MatrixSizes,
    memory: u8,
    duration: Option<&'a str>,
    platform: Platform,
}

fn build_command(plan: &Plan) -> Vec<String> {
    let workers = plan.cpus.len();
    let matrix = |workers: usize, size: u64| {
        vec![
            "--matrix".to_owned(),
            workers.to_string(),
            "--matrix-method".to_owned(),
            "prod".to_owned(),
            "--matrix-size".to_owned(),
            size.to_string(),
        ]
    };
    let vm = |workers: usize| {
        vec![
            "--vm".to_owned(),
            workers.to_string(),
            "--vm-bytes".to_owned(),
            format!("{}%", plan.memory),
        ]
    };
    let stressors = match plan.test {
        TortureTest::Smallest => matrix(workers, plan.sizes.smallest),
        TortureTest::Small => matrix(workers, plan.sizes.small),
        TortureTest::Large => vm(workers),
        TortureTest::Blend => {
            let matrix_workers = (workers / 2).max(1);
            let vm_workers = workers.saturating_sub(matrix_workers).max(1);
            [matrix(matrix_workers, plan.sizes.smallest), vm(vm_workers)].concat()
        }
    };
    let mut command = vec![STRESS_NG.to_owned()];
    command.extend(stressors);
    if plan.platform.pin {
        let cpus: Vec<String> = plan.cpus.iter().map(u32::to_string).collect();
        command.extend(["--taskset".to_owned(), cpus.join(",")]);
    }
    command.extend(["--verify".to_owned(), "--metrics-brief".to_owned()]);
    if plan.platform.thermal_zones {
        command.push("--tz".to_owned());
    }
    if let Some(duration) = plan.duration {
        command.extend(["--timeout".to_owned(), duration.to_owned()]);
    }
    command
}

#[cfg(any(target_os = "linux", target_os = "android", test))]
mod sysfs {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io;
    use std::path::Path;

    use anyhow::{Context, Result, bail};

    use super::{Caches, Core};

    pub(super) fn read_cores(sysfs: &Path) -> Result<Vec<Core>> {
        let online = read_trimmed(&sysfs.join("online"))?;
        let mut by_core: BTreeMap<(i64, i64), Vec<u32>> = BTreeMap::new();
        for cpu in parse_cpu_list(&online)? {
            let topology = sysfs.join(format!("cpu{cpu}/topology"));
            let package = read_number(&topology.join("physical_package_id"))?;
            let core = read_number(&topology.join("core_id"))?;
            by_core.entry((package, core)).or_default().push(cpu);
        }
        let mut cores: Vec<Core> = by_core
            .into_values()
            .map(|mut cpus| {
                cpus.sort_unstable();
                Core { cpus }
            })
            .collect();
        cores.sort_by_key(|core| core.cpus[0]);
        if cores.is_empty() {
            bail!("no online CPUs in {}", sysfs.display());
        }
        Ok(cores)
    }

    pub(super) fn read_caches(sysfs: &Path, cpu: u32) -> Result<Caches> {
        let dir = sysfs.join(format!("cpu{cpu}/cache"));
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Caches::default()),
            Err(error) => return Err(error).with_context(|| format!("reading {}", dir.display())),
        };
        let mut caches = Caches::default();
        for entry in entries {
            let index = entry
                .with_context(|| format!("reading {}", dir.display()))?
                .path();
            if !index
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("index"))
            {
                continue;
            }
            if read_trimmed(&index.join("type"))? == "Instruction" {
                continue;
            }
            let sharing =
                parse_cpu_list(&read_trimmed(&index.join("shared_cpu_list"))?)?.len() as u64;
            let per_thread = parse_size(&read_trimmed(&index.join("size"))?)? / sharing.max(1);
            match read_number(&index.join("level"))? {
                2 => caches.l2_per_thread = Some(per_thread),
                3 => caches.l3_per_thread = Some(per_thread),
                _ => {}
            }
        }
        Ok(caches)
    }

    pub(super) fn parse_cpu_list(text: &str) -> Result<Vec<u32>> {
        let mut cpus = Vec::new();
        for part in text
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            let first: u32 = first
                .parse()
                .with_context(|| format!("bad CPU list {text:?}"))?;
            let last: u32 = last
                .parse()
                .with_context(|| format!("bad CPU list {text:?}"))?;
            cpus.extend(first..=last);
        }
        Ok(cpus)
    }

    pub(super) fn parse_size(text: &str) -> Result<u64> {
        let (number, unit) = match text.char_indices().find(|(_, c)| !c.is_ascii_digit()) {
            Some((at, _)) => text.split_at(at),
            None => (text, ""),
        };
        let multiplier = match unit {
            "" => 1,
            "K" => 1 << 10,
            "M" => 1 << 20,
            "G" => 1 << 30,
            _ => bail!("unrecognized cache size {text:?}"),
        };
        let number: u64 = number
            .parse()
            .with_context(|| format!("unrecognized cache size {text:?}"))?;
        Ok(number * multiplier)
    }

    fn read_trimmed(path: &Path) -> Result<String> {
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Ok(text.trim().to_owned())
    }

    fn read_number(path: &Path) -> Result<i64> {
        let text = read_trimmed(path)?;
        text.parse()
            .with_context(|| format!("{} is not a number: {text:?}", path.display()))
    }
}

#[cfg(any(target_os = "macos", test))]
mod sysctl {
    use anyhow::{Result, bail};

    use super::{Caches, Core};

    /// The logical CPU numbers are only for counting workers; macOS cannot pin to them.
    pub(super) fn topology(get: &dyn Fn(&str) -> Option<u64>) -> Result<(Vec<Core>, Caches)> {
        let positive = |name: &str| get(name).filter(|&value| value > 0);
        let (cores, caches): (Vec<Core>, Caches) = match positive("hw.nperflevels") {
            Some(levels) => {
                let count: u64 = (0..levels)
                    .map(|level| positive(&format!("hw.perflevel{level}.physicalcpu")).unwrap_or(0))
                    .sum();
                let cores = (0..count)
                    .map(|cpu| Core {
                        cpus: vec![cpu as u32],
                    })
                    .collect();
                let per_cpu = |size: &str, sharing: &str| {
                    positive(size).map(|size| size / positive(sharing).unwrap_or(1))
                };
                let caches = Caches {
                    l2_per_thread: per_cpu("hw.perflevel0.l2cachesize", "hw.perflevel0.cpusperl2"),
                    l3_per_thread: per_cpu("hw.perflevel0.l3cachesize", "hw.perflevel0.cpusperl3"),
                };
                (cores, caches)
            }
            None => {
                let Some(physical) = positive("hw.physicalcpu") else {
                    bail!("sysctl reports no hw.physicalcpu");
                };
                let logical = positive("hw.logicalcpu").unwrap_or(physical).max(physical);
                let threads = logical / physical;
                let cores = (0..physical)
                    .map(|core| Core {
                        cpus: (core * threads..(core + 1) * threads)
                            .map(|cpu| cpu as u32)
                            .collect(),
                    })
                    .collect();
                let caches = Caches {
                    l2_per_thread: positive("hw.l2cachesize").map(|size| size / threads),
                    l3_per_thread: positive("hw.l3cachesize").map(|size| size / logical),
                };
                (cores, caches)
            }
        };
        if cores.is_empty() {
            bail!("sysctl reports no CPUs");
        }
        Ok((cores, caches))
    }

    #[cfg(target_os = "macos")]
    pub(super) fn read(name: &str) -> Option<u64> {
        let name = std::ffi::CString::new(name).ok()?;
        let mut value = [0u8; 8];
        let mut len = value.len();
        // SAFETY: `value` is writable for `len` bytes, and sysctlbyname writes at most
        // that many and stores the count it wrote in `len`.
        let status = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                value.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if status != 0 {
            return None;
        }
        match len {
            4 => Some(u64::from(u32::from_ne_bytes(value[..4].try_into().ok()?))),
            8 => Some(u64::from_ne_bytes(value)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Platform {
    pin: bool,
    thermal_zones: bool,
    install_hint: &'static str,
}

#[cfg(any(target_os = "linux", target_os = "android"))]
const PLATFORM: Platform = Platform {
    pin: true,
    thermal_zones: true,
    install_hint: "pacman -S stress-ng",
};

#[cfg(target_os = "macos")]
const PLATFORM: Platform = Platform {
    pin: false,
    thermal_zones: false,
    install_hint: "brew install stress-ng",
};

#[cfg(any(target_os = "linux", target_os = "android"))]
fn read_topology() -> Result<(Vec<Core>, impl Fn(u32) -> Result<Caches>)> {
    let root = std::path::Path::new(SYSFS_CPU);
    Ok((sysfs::read_cores(root)?, move |cpu| {
        sysfs::read_caches(root, cpu)
    }))
}

#[cfg(target_os = "macos")]
fn read_topology() -> Result<(Vec<Core>, impl Fn(u32) -> Result<Caches>)> {
    let (cores, caches) = sysctl::topology(&sysctl::read)?;
    Ok((cores, move |_cpu| Ok(caches)))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::HashMap;
    use std::fs;
    use std::io::Cursor;
    use std::path::Path;

    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        cpustress: Cpustress,
    }

    fn parse(args: &[&str]) -> Cpustress {
        Cli::try_parse_from(std::iter::once("cpustress").chain(args.iter().copied()))
            .unwrap()
            .cpustress
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn smt_sysfs(cores: u32, with_caches: bool) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let threads = cores * 2;
        write(&root.join("online"), &format!("0-{}\n", threads - 1));
        for cpu in 0..threads {
            let cpu_dir = root.join(format!("cpu{cpu}"));
            write(&cpu_dir.join("topology/physical_package_id"), "0\n");
            write(&cpu_dir.join("topology/core_id"), &format!("{}\n", cpu / 2));
            if !with_caches {
                continue;
            }
            let pair = format!("{}-{}\n", cpu / 2 * 2, cpu / 2 * 2 + 1);
            let all = format!("0-{}\n", threads - 1);
            for (index, kind, level, size, shared) in [
                ("index0", "Data", "1", "48K", pair.as_str()),
                ("index1", "Instruction", "1", "32K", pair.as_str()),
                ("index2", "Unified", "2", "1024K", pair.as_str()),
                ("index3", "Unified", "3", "32768K", all.as_str()),
            ] {
                let cache = cpu_dir.join("cache").join(index);
                write(&cache.join("type"), kind);
                write(&cache.join("level"), level);
                write(&cache.join("size"), size);
                write(&cache.join("shared_cpu_list"), shared);
            }
        }
        dir
    }

    fn sizes(smallest: u64, small: u64) -> MatrixSizes {
        MatrixSizes { smallest, small }
    }

    #[test]
    fn parses_cpu_lists() {
        assert_eq!(
            sysfs::parse_cpu_list("0-3,8,10-11\n").unwrap(),
            [0, 1, 2, 3, 8, 10, 11]
        );
        assert_eq!(sysfs::parse_cpu_list("5").unwrap(), [5]);
        assert!(sysfs::parse_cpu_list("0-x").is_err());
    }

    #[test]
    fn parses_cache_sizes() {
        assert_eq!(sysfs::parse_size("48K").unwrap(), 48 << 10);
        assert_eq!(sysfs::parse_size("32M").unwrap(), 32 << 20);
        assert_eq!(sysfs::parse_size("512").unwrap(), 512);
        assert!(sysfs::parse_size("4X").is_err());
    }

    #[test]
    fn reads_cores_and_caches() {
        let sysfs = smt_sysfs(4, true);
        let cores = sysfs::read_cores(sysfs.path()).unwrap();
        assert_eq!(cores.len(), 4);
        assert_eq!(cores[1], Core { cpus: vec![2, 3] });
        let caches = sysfs::read_caches(sysfs.path(), 0).unwrap();
        assert_eq!(caches.l2_per_thread, Some(512 << 10));
        assert_eq!(caches.l3_per_thread, Some((32 << 20) / 8));
    }

    #[test]
    fn missing_caches_fall_back_to_fixed_sizes() {
        let sysfs = smt_sysfs(2, false);
        let caches = sysfs::read_caches(sysfs.path(), 0).unwrap();
        assert_eq!(caches, Caches::default());
        assert_eq!(
            MatrixSizes::from_caches(caches),
            sizes(FALLBACK_SMALLEST, FALLBACK_SMALL)
        );
    }

    #[test]
    fn sizes_matrices_from_caches() {
        let caches = Caches {
            l2_per_thread: Some(512 << 10),
            l3_per_thread: Some(2 << 20),
        };
        assert_eq!(MatrixSizes::from_caches(caches), sizes(128, 256));
        let caches = Caches {
            l2_per_thread: Some(512 << 10),
            l3_per_thread: None,
        };
        assert_eq!(MatrixSizes::from_caches(caches), sizes(128, 256));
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

    const LINUX: Platform = Platform {
        pin: true,
        thermal_zones: true,
        install_hint: "",
    };
    const MACOS: Platform = Platform {
        pin: false,
        thermal_zones: false,
        install_hint: "",
    };

    fn command_on(
        platform: Platform,
        test: TortureTest,
        cpus: &[u32],
        duration: Option<&str>,
    ) -> String {
        build_command(&Plan {
            test,
            cpus,
            sizes: sizes(128, 256),
            memory: 75,
            duration,
            platform,
        })
        .join(" ")
    }

    fn command(test: TortureTest, cpus: &[u32], duration: Option<&str>) -> String {
        command_on(LINUX, test, cpus, duration)
    }

    #[test]
    fn leaves_out_pinning_and_temperatures_without_them() {
        assert_eq!(
            command_on(MACOS, TortureTest::Blend, &[0, 1, 2, 3], Some("1h")),
            "stress-ng --matrix 2 --matrix-method prod --matrix-size 128 --vm 2 --vm-bytes 75% \
             --verify --metrics-brief --timeout 1h"
        );
    }

    fn sysctl_of(values: &[(&str, u64)]) -> Result<(Vec<Core>, Caches)> {
        let values: HashMap<String, u64> = values
            .iter()
            .map(|&(name, value)| (name.to_owned(), value))
            .collect();
        sysctl::topology(&|name| values.get(name).copied())
    }

    #[test]
    fn reads_apple_silicon_sysctls() {
        let (cores, caches) = sysctl_of(&[
            ("hw.nperflevels", 2),
            ("hw.perflevel0.physicalcpu", 8),
            ("hw.perflevel0.l2cachesize", 12 << 20),
            ("hw.perflevel0.cpusperl2", 4),
            ("hw.perflevel1.physicalcpu", 2),
            ("hw.perflevel1.l2cachesize", 4 << 20),
            ("hw.perflevel1.cpusperl2", 2),
        ])
        .unwrap();
        assert_eq!(cores.len(), 10);
        assert_eq!(cores[9], Core { cpus: vec![9] });
        assert_eq!(
            caches,
            Caches {
                l2_per_thread: Some(3 << 20),
                l3_per_thread: None,
            }
        );
        assert_eq!(MatrixSizes::from_caches(caches), sizes(256, 512));
    }

    #[test]
    fn reads_intel_mac_sysctls() {
        let (cores, caches) = sysctl_of(&[
            ("hw.physicalcpu", 6),
            ("hw.logicalcpu", 12),
            ("hw.l2cachesize", 256 << 10),
            ("hw.l3cachesize", 12 << 20),
        ])
        .unwrap();
        assert_eq!(cores.len(), 6);
        assert_eq!(cores[1], Core { cpus: vec![2, 3] });
        assert_eq!(
            caches,
            Caches {
                l2_per_thread: Some(128 << 10),
                l3_per_thread: Some(1 << 20),
            }
        );
        assert!(sysctl_of(&[]).is_err());
    }

    #[test]
    fn builds_commands_for_each_test() {
        let cpus = [0, 1, 2, 3];
        assert_eq!(
            command(TortureTest::Smallest, &cpus, None),
            "stress-ng --matrix 4 --matrix-method prod --matrix-size 128 \
             --taskset 0,1,2,3 --verify --metrics-brief --tz"
        );
        assert_eq!(
            command(TortureTest::Small, &[0, 2], Some("30m")),
            "stress-ng --matrix 2 --matrix-method prod --matrix-size 256 \
             --taskset 0,2 --verify --metrics-brief --tz --timeout 30m"
        );
        assert_eq!(
            command(TortureTest::Large, &cpus, None),
            "stress-ng --vm 4 --vm-bytes 75% --taskset 0,1,2,3 --verify --metrics-brief --tz"
        );
        assert_eq!(
            command(TortureTest::Blend, &cpus, None),
            "stress-ng --matrix 2 --matrix-method prod --matrix-size 128 --vm 2 --vm-bytes 75% \
             --taskset 0,1,2,3 --verify --metrics-brief --tz"
        );
        assert_eq!(
            command(TortureTest::Blend, &[0], None),
            "stress-ng --matrix 1 --matrix-method prod --matrix-size 128 --vm 1 --vm-bytes 75% \
             --taskset 0 --verify --metrics-brief --tz"
        );
    }

    #[test]
    fn parses_arguments() {
        let args = parse(&[
            "2",
            "-c",
            "4",
            "--no-ht",
            "-t",
            "1h",
            "--nice",
            "-5",
            "--",
            "--oomable",
        ]);
        assert_eq!(args.test, Some(TortureTest::Small));
        assert_eq!(args.cores, Some(4));
        assert!(args.no_ht);
        assert_eq!(args.duration.as_deref(), Some("1h"));
        assert_eq!(args.nice, -5);
        assert_eq!(args.extra, [OsString::from("--oomable")]);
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
            &["-t", "m"],
        ] {
            assert!(
                Cli::try_parse_from(std::iter::once("cpustress").chain(bad.iter().copied()))
                    .is_err(),
                "{bad:?}"
            );
        }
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
