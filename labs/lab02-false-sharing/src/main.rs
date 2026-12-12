//! Lab 02 – False sharing (perfbook Ch. 3.1.7/3.2, Ch. 5.2.2).
//!
//! Threads increment *different* counters. If two counters live in the
//! same 64-byte cache line, every write invalidates the line in the other
//! core's cache (MESI coherence), even though no data is shared logically.
//! Padding each counter to its own cache line removes the ping-pong.
//!
//! Rust notes:
//! - `#[repr(align(64))]` on the wrapper guarantees line separation.
//! - `crossbeam_utils::CachePadded` does the same thing in the wild; here
//!   we hand-roll it so the mechanism is visible.
//! - Apple silicon uses 128-byte lines; 64 is the classic x86/perfbook
//!   size. The experiment points at `align(128)` in the README.

use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// One counter per cache line.
#[repr(align(64))]
struct PaddedCounter(AtomicU64);

impl PaddedCounter {
    fn new() -> Self {
        Self(AtomicU64::new(0))
    }
    fn inc(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

fn bench<F>(label: &str, counters: usize, per_thread: u64, run: F)
where
    F: Fn(usize, u64) -> u64,
{
    // Warm-up + best-of-3, like the book's advice to distrust first runs.
    run(counters, per_thread / 10);
    let mut best = Duration::MAX;
    let mut total = 0;
    for _ in 0..3 {
        let t = Instant::now();
        total = run(counters, per_thread);
        best = best.min(t.elapsed());
    }
    println!("{label:<28} total={total:<10} best={best:?}");
}

fn run_packed(n: usize, per_thread: u64) -> u64 {
    let counters: Vec<AtomicU64> = (0..n).map(|_| AtomicU64::new(0)).collect();
    thread::scope(|s| {
        for c in &counters {
            s.spawn(|| {
                for _ in 0..per_thread {
                    c.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    counters.iter().map(|c| c.load(Ordering::Relaxed)).sum()
}

fn run_padded(n: usize, per_thread: u64) -> u64 {
    let counters: Vec<PaddedCounter> = (0..n).map(|_| PaddedCounter::new()).collect();
    thread::scope(|s| {
        for c in &counters {
            s.spawn(|| {
                for _ in 0..per_thread {
                    c.inc();
                }
            });
        }
    });
    counters.iter().map(|c| c.get()).sum()
}

fn main() {
    let threads = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    // Not every machine has many cores; cap so both runs stay quick.
    let threads = threads.min(8);
    let per_thread = 1_000_000;

    println!(
        "size_of::<AtomicU64>()       = {} bytes",
        std::mem::size_of::<AtomicU64>()
    );
    println!(
        "size_of::<PaddedCounter>()    = {} bytes (align 64)",
        std::mem::size_of::<PaddedCounter>()
    );
    println!("threads={threads} per_thread={per_thread}\n");

    bench("packed  (all in ~1 line)", threads, per_thread, run_packed);
    bench("padded  (one line each)", threads, per_thread, run_padded);

    println!("\nTry: 1 thread (gap should vanish), then 2, 4, 8.");
    println!("Try: align(128) on Apple silicon. Try: both counters in ONE thread");
    println!("alternating – fast again, proving sharing, not atomics, is the cost.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_totals_are_exact() {
        assert_eq!(run_packed(4, 1_000), 4_000);
    }

    #[test]
    fn padded_totals_are_exact() {
        assert_eq!(run_padded(4, 1_000), 4_000);
    }

    #[test]
    fn padded_counter_really_is_line_sized() {
        assert!(std::mem::size_of::<PaddedCounter>() >= 64);
        assert_eq!(std::mem::size_of::<PaddedCounter>() % 64, 0);
    }

    #[test]
    fn single_thread_both_agree() {
        assert_eq!(run_packed(1, 5_000), run_padded(1, 5_000));
    }
}
