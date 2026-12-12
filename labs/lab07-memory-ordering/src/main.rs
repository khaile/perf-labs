//! Lab 07 – Memory ordering (perfbook Ch. 15, Appendix C; seqlock §14.3).
//!
//! Three litmus-shaped experiments:
//!
//!  A. Message passing (`data`/`ready` flags). With Release-store /
//!     Acquire-load, seeing `ready` *guarantees* the earlier data store
//!     is visible. With Relaxed everywhere it does not – on x86/ARM the
//!     hardware may still cooperate, which is precisely the trap: the
//!     compiler is allowed to break it, and on some targets does.
//!
//!  B. Store buffering (SB): two threads each store then load.
//!     SeqCst forbids the both-zero outcome; Relaxed permits it on x86
//!     (store buffers). We count outcomes, we never assert on the
//!     Relaxed half (hardware dependent), only on the SeqCst half.
//!
//!  C. Seqlock over an atomic pair: sequence counter odd = write in
//!     progress. Readers retry until the sequence is stable and even,
//!     so they never accept a torn (x != y) pair. Payload fields are
//!     atomics, so no UB – unlike a kernel seqlock over plain memory,
//!     whose Rust ports need `UnsafeCell` and a proof. Our version
//!     teaches the algorithm without the unsoundness.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering, fence};
use std::thread;

const VALUE: u64 = 42;

/// A. Message passing, correctly ordered. Returns the data observation
/// made by the reader after seeing the flag.
fn message_passing_ordered() -> u64 {
    let data = AtomicUsize::new(0);
    let ready = AtomicBool::new(false);
    thread::scope(|s| {
        let d = &data;
        let r = &ready;
        let writer = s.spawn(move || {
            d.store(VALUE as usize, Ordering::Relaxed);
            r.store(true, Ordering::Release); // publishes the data store above
        });
        let reader = s.spawn(move || {
            while !r.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
            d.load(Ordering::Relaxed) // guaranteed VALUE: Acquire pairs with Release
        });
        writer.join().unwrap();
        reader.join().unwrap() as u64
    })
}

/// A'. Same shape, Relaxed everywhere: allowed to observe `ready`
/// before the data. On x86 this usually still passes – a *permitted*
/// outcome is not a *guaranteed* one. We only count anomalies.
fn message_passing_relaxed_once() -> u64 {
    let data = AtomicUsize::new(0);
    let ready = AtomicBool::new(false);
    thread::scope(|s| {
        let d = &data;
        let r = &ready;
        let writer = s.spawn(move || {
            d.store(VALUE as usize, Ordering::Relaxed);
            r.store(true, Ordering::Relaxed);
        });
        let reader = s.spawn(move || {
            while !r.load(Ordering::Relaxed) {
                std::hint::spin_loop();
            }
            d.load(Ordering::Relaxed)
        });
        writer.join().unwrap();
        reader.join().unwrap() as u64
    })
}

/// A''. Relaxed + explicit fences (the book's Appendix C remedy in
/// atomic form): a StoreLoad fence on the writer side orders its two
/// stores on weakly-ordered hardware. The reader side still has no
/// guarantee in the language model – the proper fix is Release/Acquire
/// (A) or SeqCst (B). Fences here are shown for vocabulary, and the
/// fence-based reader variant uses Acquire semantics via a load plus
/// an Acquire fence after observing the flag.
fn message_passing_fenced() -> u64 {
    let data = AtomicUsize::new(0);
    let ready = AtomicBool::new(false);
    thread::scope(|s| {
        let d = &data;
        let r = &ready;
        let writer = s.spawn(move || {
            d.store(VALUE as usize, Ordering::Relaxed);
            fence(Ordering::Release);
            r.store(true, Ordering::Relaxed);
        });
        let reader = s.spawn(move || {
            while !r.load(Ordering::Relaxed) {
                std::hint::spin_loop();
            }
            fence(Ordering::Acquire);
            d.load(Ordering::Relaxed)
        });
        writer.join().unwrap();
        reader.join().unwrap() as u64
    })
}

// --- B. Store buffering ----------------------------------------------

fn sb_once(order: Ordering) -> (usize, usize) {
    let x = AtomicUsize::new(0);
    let y = AtomicUsize::new(0);
    thread::scope(|s| {
        let (x1, y1) = (&x, &y);
        let t1 = s.spawn(move || {
            x1.store(1, order);
            y1.load(order)
        });
        let (x2, y2) = (&x, &y);
        let t2 = s.spawn(move || {
            y2.store(1, order);
            x2.load(order)
        });
        (t1.join().unwrap(), t2.join().unwrap())
    })
}

fn sb_both_zero(order: Ordering, iters: usize) -> usize {
    let mut n = 0;
    for _ in 0..iters {
        let (r1, r2) = sb_once(order);
        if r1 == 0 && r2 == 0 {
            n += 1;
        }
    }
    n
}

// --- C. Seqlock over an atomic pair ----------------------------------

struct SeqLock {
    seq: AtomicU64, // even = stable, odd = writer in progress
    x: AtomicU64,
    y: AtomicU64,
    writer_lock: Mutex<()>, // writers exclude each other (kernel: seqlock_t uses a spinlock)
}

impl SeqLock {
    fn new() -> Self {
        Self {
            seq: AtomicU64::new(0),
            x: AtomicU64::new(0),
            y: AtomicU64::new(0),
            writer_lock: Mutex::new(()),
        }
    }

    fn write_pair(&self, v: u64) {
        let _g = self.writer_lock.lock().unwrap();
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Relaxed); // odd: readers must retry
        self.x.store(v, Ordering::Relaxed);
        self.y.store(v, Ordering::Relaxed);
        self.seq.store(s + 2, Ordering::Release); // even: pair is consistent
    }

    /// Returns a consistent (x, y) with x == y, retrying while a writer
    /// is mid-update. Bounded spin would hide livelock; writers in the
    /// tests are finite, so this terminates.
    fn read_pair(&self) -> (u64, u64) {
        loop {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let xv = self.x.load(Ordering::Relaxed);
            let yv = self.y.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Acquire);
            if s1 == s2 {
                return (xv, yv);
            }
        }
    }
}

fn main() {
    println!(
        "A message passing (Release/Acquire): {}",
        message_passing_ordered()
    );
    let anomalies: usize = (0..200)
        .map(|_| message_passing_relaxed_once() != VALUE)
        .map(|b| b as usize)
        .sum();
    println!(
        "A' message passing (Relaxed): {anomalies}/200 anomalies on this machine (0 is allowed!)"
    );
    println!("A'' message passing (fences): {}", message_passing_fenced());

    let relaxed = sb_both_zero(Ordering::Relaxed, 2_000);
    let seqcst = sb_both_zero(Ordering::SeqCst, 2_000);
    println!("B store buffering both-zero: Relaxed={relaxed}/2000 SeqCst={seqcst}/2000");

    let lock = SeqLock::new();
    thread::scope(|s| {
        let l = &lock;
        let writer = s.spawn(move || {
            for v in 1..=1_000 {
                l.write_pair(v);
            }
        });
        let reader = s.spawn(move || {
            for _ in 0..1_000 {
                let (x, y) = l.read_pair();
                assert_eq!(x, y, "torn pair");
            }
        });
        writer.join().unwrap();
        reader.join().unwrap();
    });
    println!("C seqlock pair now {:?}", lock.read_pair());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_acquire_publishes_data() {
        for _ in 0..50 {
            assert_eq!(message_passing_ordered(), VALUE);
        }
    }

    #[test]
    fn fenced_version_also_publishes() {
        for _ in 0..50 {
            assert_eq!(message_passing_fenced(), VALUE);
        }
    }

    #[test]
    fn seqcst_store_buffering_never_both_zero() {
        assert_eq!(sb_both_zero(Ordering::SeqCst, 500), 0);
    }

    #[test]
    fn seqlock_reads_are_never_torn() {
        let lock = SeqLock::new();
        lock.write_pair(7);
        assert_eq!(lock.read_pair(), (7, 7));
        thread::scope(|s| {
            let l = &lock;
            let w = s.spawn(move || {
                for v in 0..500 {
                    l.write_pair(v);
                }
            });
            let r = s.spawn(move || {
                for _ in 0..500 {
                    let (x, y) = l.read_pair();
                    assert_eq!(x, y);
                }
            });
            w.join().unwrap();
            r.join().unwrap();
        });
    }

    #[test]
    fn relaxed_message_passing_never_invents_values() {
        // Anomalies are *permitted*, but the only values that exist are
        // 0 (initial) and VALUE – never garbage. Checks the shape only.
        for _ in 0..50 {
            let v = message_passing_relaxed_once();
            assert!(v == 0 || v == VALUE, "invented value {v}");
        }
    }
}
