//! Lab 01 – Counting (perfbook Ch. 5, with Ch. 2/3/4/8 vocabulary).
//!
//! Four ways to count in parallel, from most to least synchronization:
//!   1. one shared `Mutex<u64>`        – correct, everything serializes
//!   2. one shared `AtomicU64`         – correct, hardware RMW contends
//!   3. manual load/add/store (Relaxed)– NOT correct: lost updates
//!   4. scoped threads return partials – correct, nobody contends (Ch. 8)
//!
//! Rust note: the C version of (3) with a plain `u64` would be a data race
//! (undefined behavior). Here each load/store is atomic, so interleavings
//! are defined – they just lose increments. The borrow checker forced the
//! design choice; that is the point of Ch. 4.3/8 in Rust form.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Instant;

/// (1) Lock the counter for every single increment.
fn count_with_mutex_each(n_threads: usize, per_thread: u64) -> u64 {
    let counter = Mutex::new(0u64);
    thread::scope(|s| {
        for _ in 0..n_threads {
            s.spawn(|| {
                for _ in 0..per_thread {
                    let mut g = counter.lock().unwrap();
                    *g += 1;
                }
            });
        }
    });
    *counter.lock().unwrap()
}

/// (1b) Lock once, count locally, add the batch. Same answer, far less
/// contention per unit of work – compare timings in `main`.
fn count_with_mutex_batch(n_threads: usize, per_thread: u64) -> u64 {
    let counter = Mutex::new(0u64);
    thread::scope(|s| {
        for _ in 0..n_threads {
            s.spawn(|| {
                let mut local = 0u64;
                for _ in 0..per_thread {
                    local += 1;
                }
                let mut g = counter.lock().unwrap();
                *g += local;
            });
        }
    });
    *counter.lock().unwrap()
}

/// (2) One atomic variable, `fetch_add` is a single hardware RMW.
fn count_with_atomic(n_threads: usize, per_thread: u64) -> u64 {
    let counter = AtomicU64::new(0);
    thread::scope(|s| {
        for _ in 0..n_threads {
            s.spawn(|| {
                for _ in 0..per_thread {
                    counter.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    counter.load(Ordering::Relaxed)
}

/// (3) Manual read-modify-write as three separate atomic steps.
/// Two threads can load the same value and both store value+1:
/// one increment vanishes. Result is in `1..=expected`, never above it.
fn count_with_load_store(n_threads: usize, per_thread: u64) -> u64 {
    let counter = AtomicU64::new(0);
    thread::scope(|s| {
        for _ in 0..n_threads {
            s.spawn(|| {
                for _ in 0..per_thread {
                    let v = counter.load(Ordering::Relaxed);
                    std::hint::spin_loop(); // widen the race window a touch
                    counter.store(v + 1, Ordering::Relaxed);
                }
            });
        }
    });
    counter.load(Ordering::Relaxed)
}

/// (4) Partition the work; each thread owns its partial sum and returns it
/// by value. Zero shared mutable state until the final join (Ch. 8:
/// data ownership replaces locking altogether).
fn count_with_partials(n_threads: usize, per_thread: u64) -> u64 {
    thread::scope(|s| {
        let mut hs = Vec::with_capacity(n_threads);
        for _ in 0..n_threads {
            hs.push(s.spawn(|| {
                let mut local = 0u64;
                for _ in 0..per_thread {
                    local += 1;
                }
                local
            }));
        }
        hs.into_iter().map(|h| h.join().unwrap()).sum()
    })
}

fn timed<F: FnOnce() -> u64>(label: &str, f: F) {
    let want_note = "";
    let t = Instant::now();
    let got = f();
    println!(
        "{label:<38} result={got:<12} elapsed={:?} {want_note}",
        t.elapsed()
    );
}

fn main() {
    let threads = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let per_thread = 2_000_000;
    let expected = threads as u64 * per_thread;
    println!(
        "threads={threads} per_thread={per_thread} expected={expected}\n(run with --release for meaningful timings)"
    );

    timed("Mutex, lock per increment", || {
        count_with_mutex_each(threads, per_thread)
    });
    timed("Mutex, lock once (batched)", || {
        count_with_mutex_batch(threads, per_thread)
    });
    timed("AtomicU64 fetch_add", || {
        count_with_atomic(threads, per_thread)
    });
    timed("AtomicU64 load/store (BROKEN)", || {
        count_with_load_store(threads, per_thread)
    });
    timed("Owned partial sums (no sharing)", || {
        count_with_partials(threads, per_thread)
    });

    println!("\nExperiment: raise `per_thread` to 2_000_000 and re-run --release.");
    println!("Which two stay exact? Which two get relatively faster as threads grow?");
    println!("Why is `Mutex, lock once` not really a parallel counter at all?");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutex_counter_is_exact() {
        assert_eq!(count_with_mutex_each(4, 10_000), 40_000);
        assert_eq!(count_with_mutex_batch(4, 10_000), 40_000);
    }

    #[test]
    fn atomic_counter_is_exact() {
        assert_eq!(count_with_atomic(4, 10_000), 40_000);
    }

    #[test]
    fn load_store_counter_only_loses() {
        let got = count_with_load_store(4, 2_000);
        assert!(got <= 8_000, "must never exceed expected, got {got}");
        assert!(got > 0);
    }

    #[test]
    fn partial_sums_are_exact() {
        assert_eq!(count_with_partials(4, 10_000), 40_000);
        assert_eq!(count_with_partials(1, 10_000), 10_000);
        assert_eq!(count_with_partials(8, 0), 0);
    }
}
