use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use anyhow::{Result, bail};
use rand::{RngExt, SeedableRng, rngs::StdRng};

pub struct Matrices {
    n: usize,
    a: Vec<f64>,
    b: Vec<f64>,
    reference: Vec<f64>,
}

impl Matrices {
    pub fn new(n: usize) -> Self {
        let mut rng = StdRng::seed_from_u64(0x9e37_79b9_7f4a_7c15);
        let mut next = || rng.random_range(-1.0..1.0);
        let a: Vec<f64> = (0..n * n).map(|_| next()).collect();
        let b: Vec<f64> = (0..n * n).map(|_| next()).collect();
        let mut reference = vec![0.0; n * n];
        multiply(n, &a, &b, &mut reference);
        Self { n, a, b, reference }
    }

    pub const fn size(&self) -> usize {
        self.n
    }

    pub fn flops(&self) -> u64 {
        2 * u64::try_from(self.n)
            .expect("matrix dimension is bounded by MAX_MATRIX_SIZE")
            .pow(3)
    }
}

/// Column-major `out = a * b` for n×n matrices, on the calling thread.
fn multiply(n: usize, a: &[f64], b: &[f64], out: &mut [f64]) {
    assert!(a.len() == n * n && b.len() == n * n && out.len() == n * n);
    let stride = isize::try_from(n).expect("matrix dimension fits in isize");
    // SAFETY: all three slices hold n×n values laid out column-major with column stride n and
    // row stride 1, so every index gemm touches is in bounds, and `out` aliases neither input.
    unsafe {
        gemm::gemm(
            n,
            n,
            n,
            out.as_mut_ptr(),
            stride,
            1,
            false,
            a.as_ptr(),
            stride,
            1,
            b.as_ptr(),
            stride,
            1,
            0.0,
            1.0,
            false,
            false,
            false,
            gemm::Parallelism::None,
        );
    }
}

fn mismatches(out: &[f64], reference: &[f64]) -> usize {
    out.iter()
        .zip(reference)
        .filter(|(value, expected)| value.to_bits() != expected.to_bits())
        .count()
}

pub fn run(matrices: &Matrices, stop: &AtomicBool, iterations: &AtomicU64) -> Result<()> {
    let n = matrices.n;
    let mut out = vec![0.0; n * n];
    let mut iteration = 0_u64;
    while !stop.load(Ordering::Relaxed) {
        out.fill(0.0);
        multiply(n, &matrices.a, &matrices.b, &mut out);
        iteration += 1;
        let wrong = mismatches(&out, &matrices.reference);
        if wrong > 0 {
            bail!(
                "matrix result wrong on iteration {iteration}: {wrong} of {} values differ",
                out.len()
            );
        }
        iterations.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplies_like_the_textbook() {
        let matrices = Matrices::new(48);
        let n = matrices.n;
        let at = |m: &[f64], row: usize, col: usize| m[row + col * n];
        for row in 0..n {
            for col in 0..n {
                let expected: f64 = (0..n)
                    .map(|k| at(&matrices.a, row, k) * at(&matrices.b, k, col))
                    .sum();
                assert!((at(&matrices.reference, row, col) - expected).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn repeats_bit_for_bit() {
        let matrices = Matrices::new(64);
        let mut out = vec![0.0; 64 * 64];
        multiply(64, &matrices.a, &matrices.b, &mut out);
        assert_eq!(mismatches(&out, &matrices.reference), 0);
    }

    #[test]
    fn stops_on_a_wrong_result() {
        let mut matrices = Matrices::new(32);
        matrices.reference[5] = f64::from_bits(matrices.reference[5].to_bits() ^ 1);
        let iterations = AtomicU64::new(0);
        let error = run(&matrices, &AtomicBool::new(false), &iterations).unwrap_err();
        assert_eq!(
            error.to_string(),
            "matrix result wrong on iteration 1: 1 of 1024 values differ"
        );
        assert_eq!(iterations.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn runs_until_stopped() {
        let matrices = Matrices::new(32);
        assert!(run(&matrices, &AtomicBool::new(true), &AtomicU64::new(0)).is_ok());
    }
}
