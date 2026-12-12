use std::fmt;
use std::hint;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use anyhow::{Result, bail};

/// Words between checks of the stop flag, 2 MiB.
const CHUNK: usize = 1 << 18;
const REPORTED_ERRORS: usize = 5;

struct Progress<'a> {
    stop: &'a AtomicBool,
    bytes: &'a AtomicU64,
}

impl Progress<'_> {
    fn advance(&self, words: usize) -> bool {
        self.bytes.fetch_add((words * 8) as u64, Ordering::Relaxed);
        !self.stop.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
struct Errors {
    count: usize,
    first: Vec<(usize, u64, u64)>,
}

impl Errors {
    fn record(&mut self, word: usize, expected: u64, actual: u64) {
        self.count += 1;
        if self.first.len() < REPORTED_ERRORS {
            self.first.push((word, expected, actual));
        }
    }
}

impl fmt::Display for Errors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} memory errors", self.count)?;
        for (word, expected, actual) in &self.first {
            write!(
                f,
                "; offset {:#x}: expected {expected:#018x}, read {actual:#018x}",
                word * 8
            )?;
        }
        Ok(())
    }
}

pub fn run(words: usize, stop: &AtomicBool, bytes: &AtomicU64) -> Result<()> {
    let mut memory = vec![0_u64; words];
    let progress = Progress { stop, bytes };
    let mut pass = 0;
    loop {
        let mut errors = Errors::default();
        let finished = run_pass(&mut memory, pass, &progress, &mut errors);
        if errors.count > 0 {
            bail!("{errors} (pass {})", pass + 1);
        }
        if !finished {
            return Ok(());
        }
        pass += 1;
    }
}

const fn pattern(pass: u64) -> u64 {
    if pass.is_multiple_of(2) {
        1 << ((pass / 2) % 64)
    } else {
        let mut z = pass.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn run_pass(memory: &mut [u64], pass: u64, progress: &Progress, errors: &mut Errors) -> bool {
    let seed = pattern(pass);
    let value = pattern(pass.wrapping_add(1));
    fill(memory, |word| word as u64 ^ seed, progress)
        && check_then_write(
            memory,
            |word| word as u64 ^ seed,
            |_| value,
            false,
            progress,
            errors,
        )
        && check_then_write(memory, |_| value, |_| !value, false, progress, errors)
        && check_then_write(memory, |_| !value, |_| value, true, progress, errors)
        && check(memory, |_| value, progress, errors)
}

fn fill(memory: &mut [u64], value: impl Fn(usize) -> u64, progress: &Progress) -> bool {
    for (index, chunk) in memory.chunks_mut(CHUNK).enumerate() {
        let base = index * CHUNK;
        for (offset, word) in chunk.iter_mut().enumerate() {
            *word = value(base + offset);
        }
        if !progress.advance(chunk.len()) {
            return false;
        }
    }
    hint::black_box(memory.as_mut_ptr());
    true
}

fn check(
    memory: &[u64],
    expected: impl Fn(usize) -> u64,
    progress: &Progress,
    errors: &mut Errors,
) -> bool {
    for (index, chunk) in memory.chunks(CHUNK).enumerate() {
        let base = index * CHUNK;
        for (offset, &actual) in chunk.iter().enumerate() {
            let want = expected(base + offset);
            if actual != want {
                errors.record(base + offset, want, actual);
            }
        }
        if !progress.advance(chunk.len()) {
            return false;
        }
    }
    true
}

fn check_then_write(
    memory: &mut [u64],
    expected: impl Fn(usize) -> u64,
    written: impl Fn(usize) -> u64,
    descending: bool,
    progress: &Progress,
    errors: &mut Errors,
) -> bool {
    let chunks = memory.len().div_ceil(CHUNK);
    for step in 0..chunks {
        let index = if descending { chunks - 1 - step } else { step };
        let base = index * CHUNK;
        let end = (base + CHUNK).min(memory.len());
        let chunk = &mut memory[base..end];
        let mut visit = |offset: usize, word: &mut u64| {
            let want = expected(base + offset);
            if *word != want {
                errors.record(base + offset, want, *word);
            }
            *word = written(base + offset);
        };
        if descending {
            chunk
                .iter_mut()
                .enumerate()
                .rev()
                .for_each(|(offset, word)| visit(offset, word));
        } else {
            chunk
                .iter_mut()
                .enumerate()
                .for_each(|(offset, word)| visit(offset, word));
        }
        let len = chunk.len();
        if !progress.advance(len) {
            return false;
        }
    }
    hint::black_box(memory.as_mut_ptr());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress<'a>(stop: &'a AtomicBool, bytes: &'a AtomicU64) -> Progress<'a> {
        Progress { stop, bytes }
    }

    #[test]
    fn clean_memory_passes() {
        let (stop, bytes) = (AtomicBool::new(false), AtomicU64::new(0));
        let mut memory = vec![0; CHUNK * 2 + 7];
        for pass in 0..4 {
            let mut errors = Errors::default();
            assert!(run_pass(
                &mut memory,
                pass,
                &progress(&stop, &bytes),
                &mut errors
            ));
            assert_eq!(errors.count, 0);
        }
        assert_eq!(
            bytes.load(Ordering::Relaxed),
            4 * 5 * memory.len() as u64 * 8
        );
    }

    #[test]
    fn finds_a_flipped_bit() {
        let (stop, bytes) = (AtomicBool::new(false), AtomicU64::new(0));
        let progress = progress(&stop, &bytes);
        let mut memory = vec![0; CHUNK + 3];
        assert!(fill(&mut memory, |word| word as u64, &progress));
        memory[CHUNK + 1] ^= 1 << 40;
        let mut errors = Errors::default();
        assert!(check(&memory, |word| word as u64, &progress, &mut errors));
        assert_eq!(errors.count, 1);
        let word = CHUNK + 1;
        assert_eq!(errors.first, [(word, word as u64, word as u64 ^ (1 << 40))]);
        assert_eq!(
            errors.to_string(),
            format!(
                "1 memory errors; offset {:#x}: expected {:#018x}, read {:#018x}",
                word * 8,
                word,
                word as u64 ^ (1 << 40)
            )
        );
    }

    #[test]
    fn descending_writes_cover_every_word() {
        let (stop, bytes) = (AtomicBool::new(false), AtomicU64::new(0));
        let progress = progress(&stop, &bytes);
        let mut memory = vec![7; CHUNK + 5];
        let mut errors = Errors::default();
        assert!(check_then_write(
            &mut memory,
            |_| 7,
            |word| word as u64,
            true,
            &progress,
            &mut errors
        ));
        assert_eq!(errors.count, 0);
        assert!(
            memory
                .iter()
                .enumerate()
                .all(|(word, &value)| value == word as u64)
        );
    }

    #[test]
    fn stops_when_asked() {
        let (stop, bytes) = (AtomicBool::new(true), AtomicU64::new(0));
        assert!(run(CHUNK * 3, &stop, &bytes).is_ok());
        assert_eq!(bytes.load(Ordering::Relaxed), CHUNK as u64 * 8);
    }

    #[test]
    fn patterns_walk_a_bit_and_alternate_with_noise() {
        assert_eq!(pattern(0), 1);
        assert_eq!(pattern(2), 2);
        assert_eq!(pattern(128), 1);
        assert_ne!(pattern(1), pattern(3));
    }
}
