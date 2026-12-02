use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use anyhow::{Context, Result, bail};

#[derive(Debug, PartialEq, Eq)]
pub struct Core {
    pub cpus: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caches {
    pub l2_per_thread: Option<u64>,
    pub l3_per_thread: Option<u64>,
}

pub fn read_cores(sysfs: &Path) -> Result<Vec<Core>> {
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

pub fn read_caches(sysfs: &Path, cpu: u32) -> Result<Caches> {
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
        let sharing = parse_cpu_list(&read_trimmed(&index.join("shared_cpu_list"))?)?.len() as u64;
        let per_thread = parse_size(&read_trimmed(&index.join("size"))?)? / sharing.max(1);
        match read_number(&index.join("level"))? {
            2 => caches.l2_per_thread = Some(per_thread),
            3 => caches.l3_per_thread = Some(per_thread),
            _ => {}
        }
    }
    Ok(caches)
}

pub fn parse_cpu_list(text: &str) -> Result<Vec<u32>> {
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

pub fn parse_size(text: &str) -> Result<u64> {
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
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(text.trim().to_owned())
}

fn read_number(path: &Path) -> Result<i64> {
    let text = read_trimmed(path)?;
    text.parse()
        .with_context(|| format!("{} is not a number: {text:?}", path.display()))
}

pub fn read_mem_available(meminfo: &Path) -> Result<u64> {
    let text =
        fs::read_to_string(meminfo).with_context(|| format!("reading {}", meminfo.display()))?;
    let kib = text
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))
        .and_then(|rest| rest.trim().strip_suffix("kB"))
        .and_then(|number| number.trim().parse::<u64>().ok())
        .with_context(|| format!("no MemAvailable in {}", meminfo.display()))?;
    Ok(kib * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn parses_cpu_lists() {
        assert_eq!(
            parse_cpu_list("0-3,8,10-11\n").unwrap(),
            [0, 1, 2, 3, 8, 10, 11]
        );
        assert_eq!(parse_cpu_list("5").unwrap(), [5]);
        assert!(parse_cpu_list("0-x").is_err());
    }

    #[test]
    fn parses_cache_sizes() {
        assert_eq!(parse_size("48K").unwrap(), 48 << 10);
        assert_eq!(parse_size("32M").unwrap(), 32 << 20);
        assert_eq!(parse_size("512").unwrap(), 512);
        assert!(parse_size("4X").is_err());
    }

    #[test]
    fn reads_cores_and_caches() {
        let sysfs = smt_sysfs(4, true);
        let cores = read_cores(sysfs.path()).unwrap();
        assert_eq!(cores.len(), 4);
        assert_eq!(cores[1], Core { cpus: vec![2, 3] });
        let caches = read_caches(sysfs.path(), 0).unwrap();
        assert_eq!(caches.l2_per_thread, Some(512 << 10));
        assert_eq!(caches.l3_per_thread, Some((32 << 20) / 8));
    }

    #[test]
    fn missing_caches_read_as_unknown() {
        let sysfs = smt_sysfs(2, false);
        assert_eq!(read_caches(sysfs.path(), 0).unwrap(), Caches::default());
    }

    #[test]
    fn reads_available_memory() {
        let dir = tempfile::tempdir().unwrap();
        let meminfo = dir.path().join("meminfo");
        write(
            &meminfo,
            "MemTotal:       131072000 kB\nMemFree:         1000 kB\nMemAvailable:   65536000 kB\n",
        );
        assert_eq!(read_mem_available(&meminfo).unwrap(), 65_536_000 * 1024);
        write(&meminfo, "MemTotal: 1 kB\n");
        assert!(read_mem_available(&meminfo).is_err());
    }
}
