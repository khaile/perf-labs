//! Lab 06 – Toy RCU (perfbook Ch. 9, §14.5-ish, Appendix B).
//!
//! Kernel RCU in one paragraph: readers walk a data structure with no
//! locking; writers publish a new version and retire the old one;
//! reclamation waits out a grace period so no reader can still touch
//! the old memory. This lab builds the same shape from safe Rust:
//!
//!   * Readers: clone an `Arc<HashMap<..>>` snapshot (brief read lock),
//!     then read the immutable map with **no lock held** – the fastpath.
//!   * Writer: copy-on-write – build a new map, publish by swapping the
//!     `Arc` under the write lock, retire the old `Arc`.
//!   * Reclamation: `Arc` strong counts *are* the grace-period detector.
//!     An old snapshot is freed only when the last reader drops its
//!     clone; `reclaim()` reports how many retired snapshots died.
//!
//! What differs from the kernel: publication needs a brief lock here
//! (kernel RCU publishes with a single store + barrier), and the
//! "grace period" is reference counting, not quiescent-state detection.
//! Appendix B's toy RCUs make the same simplifications in C.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

type Snapshot = Arc<HashMap<String, u64>>;

struct RcuMap {
    current: RwLock<Snapshot>,
    write_lock: Mutex<()>, // serializes writers only; readers never take it
    retired: Mutex<Vec<Snapshot>>,
    epoch: AtomicU64,
}

impl RcuMap {
    fn new() -> Self {
        Self {
            current: RwLock::new(Arc::new(HashMap::new())),
            write_lock: Mutex::new(()),
            retired: Mutex::new(Vec::new()),
            epoch: AtomicU64::new(0),
        }
    }

    /// Reader path: grab a snapshot `Arc`, drop the lock, then read
    /// lock-free. The snapshot cannot change under us – it is immutable
    /// and we co-own it.
    fn get(&self, key: &str) -> Option<u64> {
        let snap = Arc::clone(&self.current.read().unwrap());
        snap.get(key).copied()
    }

    /// Pin a snapshot to read many keys consistently (one epoch).
    fn snapshot(&self) -> Snapshot {
        Arc::clone(&self.current.read().unwrap())
    }

    fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Relaxed)
    }

    /// Writer path: copy the current map, mutate the copy, publish,
    /// retire the old version. O(n) per write – the price RCU pays to
    /// keep reads (the common case) lock-free.
    fn put(&self, key: &str, value: u64) {
        let _writer = self.write_lock.lock().unwrap();
        let old = self.snapshot();
        let mut next: HashMap<String, u64> = (*old).clone();
        next.insert(key.to_string(), value);
        let new = Arc::new(next);
        *self.current.write().unwrap() = Arc::clone(&new);
        self.retired.lock().unwrap().push(old);
        self.epoch.fetch_add(1, Ordering::Relaxed);
        // `new`/`old` drop here: the map keeps publication alive,
        // the retired list keeps the old snapshot until reclaim().
    }

    /// Grace-period reclamation: drop retired snapshots nobody reads.
    /// Returns how many were actually freed. A snapshot with
    /// strong_count > 1 still has a live reader (or a test's handle).
    fn reclaim(&self) -> usize {
        let mut retired = self.retired.lock().unwrap();
        let before = retired.len();
        retired.retain(|snap| Arc::strong_count(snap) > 1);
        before - retired.len()
    }

    fn version(&self, key: &str) -> u64 {
        self.get(key).unwrap_or(0)
    }
}

fn main() {
    let map = RcuMap::new();
    map.put("connections", 10);
    map.reclaim(); // clears the retired initial (empty) epoch

    let pinned = map.snapshot();
    map.put("connections", 20);
    println!(
        "pinned snapshot sees {} (old epoch)",
        pinned.get("connections").unwrap()
    );
    println!(
        "fresh readers    see {} (new epoch)",
        map.version("connections")
    );
    println!("epoch={} retired={} reclaimable={}", map.epoch(), 1, {
        // pinned still alive here, so nothing to reclaim yet
        map.reclaim()
    });

    drop(pinned);
    println!(
        "after dropping pinned snapshot: reclaimed={}",
        map.reclaim()
    );

    // Concurrent readers observe monotone versions of one hot key.
    thread::scope(|s| {
        let m = &map;
        s.spawn(move || {
            for v in 21..=120 {
                m.put("connections", v);
            }
        });
        for _ in 0..3 {
            let m = &map;
            s.spawn(move || {
                let mut last = 0u64;
                for _ in 0..200 {
                    let v = m.version("connections");
                    assert!(v >= last, "version went backwards: {v} < {last}");
                    last = v;
                }
            });
        }
    });
    println!(
        "final connections={} epoch={}",
        map.version("connections"),
        map.epoch()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_snapshot_keeps_old_epoch() {
        let map = RcuMap::new();
        map.put("k", 1);
        let snap = map.snapshot();
        map.put("k", 2);
        assert_eq!(snap.get("k"), Some(&1), "old snapshot must be immutable");
        assert_eq!(map.get("k"), Some(2));
    }

    #[test]
    fn reclaim_waits_for_readers() {
        let map = RcuMap::new();
        map.put("k", 1);
        assert_eq!(
            map.reclaim(),
            1,
            "the initial empty epoch retires immediately"
        );
        let snap = map.snapshot();
        map.put("k", 2);
        assert_eq!(map.reclaim(), 0, "pinned snapshot is still read");
        drop(snap);
        assert_eq!(map.reclaim(), 1, "now the retired epoch can die");
    }

    #[test]
    fn readers_observe_monotone_versions() {
        let map = RcuMap::new();
        map.put("v", 0);
        thread::scope(|s| {
            let m = &map;
            s.spawn(move || {
                for i in 1..=100 {
                    m.put("v", i);
                }
            });
            for _ in 0..4 {
                let m = &map;
                s.spawn(move || {
                    let mut last = 0u64;
                    for _ in 0..300 {
                        let v = m.version("v");
                        assert!(v >= last);
                        last = v;
                    }
                });
            }
        });
        assert_eq!(map.version("v"), 100);
    }

    #[test]
    fn empty_map_reads_none() {
        let map = RcuMap::new();
        assert_eq!(map.get("missing"), None);
        assert_eq!(map.version("missing"), 0);
    }
}
