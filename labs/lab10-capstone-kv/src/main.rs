//! Lab 10 — Capstone: a sharded key-value store (perfbook Ch. 13).
//!
//! Everything from earlier labs, assembled:
//!   * Sharding/partitioning (Ch. 6): 16 independent `Mutex<HashMap>`s;
//!     keys route by FNV-1a hash, so unrelated keys never contend.
//!   * Per-shard counters (Ch. 5): one `AtomicU64` per shard counts ops
//!     with `Relaxed` fetch_add — approximate statistics, §5.2 style.
//!     Exactness lives in the shard lock; the counter is telemetry.
//!   * Deferred processing (Ch. 9): `remove` only *tombstones* a key
//!     and enqueues a generation-stamped cleanup job; `compact()`
//!     physically erases later. The generation stamp is what stops a
//!     stale cleanup from erasing a key that was removed, revived by
//!     `put`, and is now alive again — the classic deferred-work race.
//!   * Validation (Ch. 11): concurrent tests assert exact totals where
//!     the design is exact (hot-key increments under the shard lock)
//!     and only invariants where it is approximate (op counters).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread;

const SHARDS: usize = 16;

fn fnv1a(key: &str) -> usize {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (hash as usize) % SHARDS
}

#[derive(Default)]
struct Shard {
    values: HashMap<String, i64>,
    tombstones: HashMap<String, u64>, // key -> removal generation
}

/// One pending physical cleanup: erase `key` only if it is still
/// tombstoned at exactly this generation.
struct CleanupJob {
    key: String,
    generation: u64,
}

struct ShardedKv {
    shards: Vec<Mutex<Shard>>,
    ops: Vec<AtomicU64>, // per-shard approximate op counters (Ch. 5)
    pending: Mutex<VecDeque<CleanupJob>>,
    next_generation: AtomicU64,
}

impl ShardedKv {
    fn new() -> Self {
        Self {
            shards: (0..SHARDS).map(|_| Mutex::new(Shard::default())).collect(),
            ops: (0..SHARDS).map(|_| AtomicU64::new(0)).collect(),
            pending: Mutex::new(VecDeque::new()),
            next_generation: AtomicU64::new(1),
        }
    }

    fn shard(&self, key: &str) -> (usize, MutexGuard<'_, Shard>) {
        let idx = fnv1a(key);
        self.ops[idx].fetch_add(1, Ordering::Relaxed);
        (idx, self.shards[idx].lock().unwrap())
    }

    fn get(&self, key: &str) -> Option<i64> {
        let (_idx, shard) = self.shard(key);
        if shard.tombstones.contains_key(key) {
            None
        } else {
            shard.values.get(key).copied()
        }
    }

    fn put(&self, key: &str, value: i64) {
        let (_idx, mut shard) = self.shard(key);
        shard.tombstones.remove(key); // revives a tombstoned key, invalidating its cleanup job
        shard.values.insert(key.to_string(), value);
    }

    /// Atomic under the shard lock: concurrent increments never lose updates.
    fn incr(&self, key: &str, delta: i64) -> i64 {
        let (_idx, mut shard) = self.shard(key);
        shard.tombstones.remove(key);
        let entry = shard.values.entry(key.to_string()).or_insert(0);
        *entry += delta;
        *entry
    }

    /// Logical delete now, physical delete at compaction (deferred work).
    fn remove(&self, key: &str) -> bool {
        let (_idx, mut shard) = self.shard(key);
        let live = !shard.tombstones.contains_key(key) && shard.values.contains_key(key);
        if !live {
            return false;
        }
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        shard.tombstones.insert(key.to_string(), generation);
        self.pending.lock().unwrap().push_back(CleanupJob {
            key: key.to_string(),
            generation,
        });
        true
    }

    /// Drain pending cleanups. A job erases only if the key's tombstone
    /// generation still matches — a revived key survives compaction.
    /// Returns how many keys were physically erased.
    fn compact(&self) -> usize {
        let jobs: Vec<_> = self.pending.lock().unwrap().drain(..).collect();
        let mut erased = 0;
        for job in jobs {
            let idx = fnv1a(&job.key);
            let mut shard = self.shards[idx].lock().unwrap();
            if shard.tombstones.get(&job.key) == Some(&job.generation) {
                shard.tombstones.remove(&job.key);
                shard.values.remove(&job.key);
                erased += 1;
            }
        }
        erased
    }

    /// Physical entries still stored (including tombstoned ones awaiting
    /// compaction) — the gap vs. logical size is the deferred-work debt.
    fn physical_len(&self) -> usize {
        self.shards
            .iter()
            .map(|s| s.lock().unwrap().values.len())
            .sum()
    }

    fn logical_len(&self) -> usize {
        self.shards
            .iter()
            .map(|s| {
                let shard = s.lock().unwrap();
                shard
                    .values
                    .keys()
                    .filter(|k| !shard.tombstones.contains_key(*k))
                    .count()
            })
            .sum()
    }

    /// Approximate total operations (per-shard Relaxed counters, §5.2).
    /// Sum is exact once no thread is mid-operation; treat as telemetry.
    fn total_ops(&self) -> u64 {
        self.ops.iter().map(|c| c.load(Ordering::Relaxed)).sum()
    }
}

fn main() {
    let kv = ShardedKv::new();
    thread::scope(|s| {
        // Each thread owns a key range (Lab 03 ownership) + one hot key.
        for t in 0..4 {
            let kv = &kv;
            s.spawn(move || {
                for i in 0..1_000 {
                    kv.put(&format!("t{t}-k{i}"), i);
                    kv.incr("hot", 1);
                }
            });
        }
    });
    println!(
        "after load: logical={} physical={} hot={:?} ops~{}",
        kv.logical_len(),
        kv.physical_len(),
        kv.get("hot"),
        kv.total_ops()
    );

    kv.remove("t0-k0");
    kv.remove("t0-k1");
    kv.put("t0-k1", 999); // revive before compaction: cleanup job is now stale
    println!(
        "removed t0-k0, revived t0-k1: logical={} physical={} t0-k1={:?}",
        kv.logical_len(),
        kv.physical_len(),
        kv.get("t0-k1")
    );
    let erased = kv.compact();
    println!(
        "compact erased {erased} (expect 1); physical={} t0-k1={:?}",
        kv.physical_len(),
        kv.get("t0-k1")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_put_get_incr_remove() {
        let kv = ShardedKv::new();
        assert_eq!(kv.get("a"), None);
        kv.put("a", 5);
        assert_eq!(kv.get("a"), Some(5));
        assert_eq!(kv.incr("a", 3), 8);
        assert_eq!(kv.incr("b", 1), 1);
        assert!(kv.remove("a"));
        assert_eq!(kv.get("a"), None);
        assert!(!kv.remove("a"), "double remove reports false");
    }

    #[test]
    fn tombstone_defers_physical_delete() {
        let kv = ShardedKv::new();
        kv.put("x", 1);
        kv.remove("x");
        assert_eq!(kv.logical_len(), 0);
        assert_eq!(kv.physical_len(), 1, "entry still stored until compact");
        assert_eq!(kv.compact(), 1);
        assert_eq!(kv.physical_len(), 0);
    }

    #[test]
    fn revived_key_survives_stale_cleanup() {
        // The deferred-work race: remove → put → compact must not erase.
        let kv = ShardedKv::new();
        kv.put("k", 1);
        kv.remove("k");
        kv.put("k", 2);
        assert_eq!(kv.compact(), 0, "stale cleanup job must be skipped");
        assert_eq!(kv.get("k"), Some(2));
        assert_eq!(kv.physical_len(), 1);
    }

    #[test]
    fn hot_key_increments_are_exact_under_contention() {
        let kv = ShardedKv::new();
        thread::scope(|s| {
            for t in 0..8 {
                let kv = &kv;
                s.spawn(move || {
                    for i in 0..2_000 {
                        kv.incr("hot", 1);
                        kv.put(&format!("t{t}-{i}"), i);
                    }
                });
            }
        });
        assert_eq!(kv.logical_len(), 16_001);
        // Op counter increments before locking; with all threads joined
        // the approximate sum is in fact exact at this quiescent point.
        assert_eq!(kv.total_ops(), 8 * 4_000);
        assert_eq!(kv.get("hot"), Some(16_000));
    }

    #[test]
    fn same_key_routing_is_stable() {
        for _ in 0..100 {
            assert_eq!(fnv1a("stable"), fnv1a("stable"));
        }
    }
}
