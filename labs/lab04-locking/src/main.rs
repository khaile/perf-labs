//! Lab 04 — Locking (perfbook Ch. 7, fastpath §6.4.1).
//!
//! Two lock strategies for transferring between accounts:
//!   * ordered: always lock the lower account index first — deadlock-free
//!     by construction, may block (used in Lab 09's invariant test too).
//!   * try-lock + backoff: never block holding a lock; retry on failure.
//!     Deadlock-free, but progress is probabilistic — and it *can* livelock
//!     under contention, unlike the ordered version.
//!
//! Plus the reader/writer fastpath: `RwLock` reads run in parallel;
//! writers exclude everyone. Guarding read-mostly config is §6.4.1's
//! canonical example. Also note what std does *not* give you: lock
//! upgrading (read → write) deadlocks in place, and poisoning turns a
//! panicked holder's unlock into an `Err` you must handle.

use std::collections::HashMap;
use std::sync::{Mutex, RwLock};
use std::thread;

// --- Bank ------------------------------------------------------------

struct Bank {
    accounts: Vec<Mutex<i64>>,
}

impl Bank {
    fn new(opening: &[i64]) -> Self {
        Self {
            accounts: opening.iter().map(|&b| Mutex::new(b)).collect(),
        }
    }

    fn total(&self) -> i64 {
        self.accounts.iter().map(|a| *a.lock().unwrap()).sum()
    }

    fn balance(&self, i: usize) -> i64 {
        *self.accounts[i].lock().unwrap()
    }

    /// Ordered locking: lower index first, always. Deadlock-free.
    /// Returns false (no change) if `from` cannot cover `amt`.
    fn transfer_ordered(&self, from: usize, to: usize, amt: i64) -> bool {
        if from == to {
            return true;
        }
        let (first, second) = if from < to {
            (&self.accounts[from], &self.accounts[to])
        } else {
            (&self.accounts[to], &self.accounts[from])
        };
        let mut g_first = first.lock().unwrap();
        let mut g_second = second.lock().unwrap();
        let (src, dst) = if from < to {
            (&mut *g_first, &mut *g_second)
        } else {
            (&mut *g_second, &mut *g_first)
        };
        if *src < amt {
            return false;
        }
        *src -= amt;
        *dst += amt;
        true
    }

    /// Try-lock + backoff: grab both or neither, release and retry.
    /// `attempts` bounds the loop so callers can fall back to ordering.
    fn transfer_try(&self, from: usize, to: usize, amt: i64) -> bool {
        if from == to {
            return true;
        }
        for _ in 0..1_000 {
            let Ok(mut g_from) = self.accounts[from].try_lock() else {
                thread::yield_now();
                continue;
            };
            let Ok(mut g_to) = self.accounts[to].try_lock() else {
                drop(g_from); // release before retry: never wait holding a lock
                thread::yield_now();
                continue;
            };
            if *g_from < amt {
                return false;
            }
            *g_from -= amt;
            *g_to += amt;
            return true;
        }
        false // gave up: caller may retry or fall back to ordered locking
    }
}

// --- Read-mostly config (RwLock fastpath) ----------------------------

struct Config {
    map: RwLock<HashMap<String, String>>,
}

impl Config {
    fn new() -> Self {
        Self {
            map: RwLock::new(HashMap::new()),
        }
    }
    /// Parallel fastpath: many readers at once, clone out the value.
    fn get(&self, key: &str) -> Option<String> {
        self.map.read().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, val: &str) {
        self.map
            .write()
            .unwrap()
            .insert(key.to_string(), val.to_string());
    }
}

fn main() {
    let bank = Bank::new(&[1_000_000; 8]);
    let before = bank.total();
    thread::scope(|s| {
        for t in 0..8 {
            let bank = &bank;
            s.spawn(move || {
                for i in 0..5_000 {
                    let from = (t + i) % 8;
                    let to = (t + i + 1) % 8;
                    if i % 2 == 0 {
                        bank.transfer_ordered(from, to, 3);
                    } else {
                        // probabilistic: retry the try-lock version a few times
                        for _ in 0..5 {
                            if bank.transfer_try(from, to, 3) {
                                break;
                            }
                        }
                    }
                }
            });
        }
    });
    println!(
        "bank total before={before} after={} (must match), account 0={}",
        bank.total(),
        bank.balance(0)
    );

    let cfg = Config::new();
    cfg.set("region", "eu-west");
    thread::scope(|s| {
        for _ in 0..4 {
            let cfg = &cfg;
            s.spawn(move || {
                for _ in 0..1_000 {
                    assert_eq!(cfg.get("region").as_deref(), Some("eu-west"));
                }
            });
        }
        let cfg2 = &cfg;
        s.spawn(move || cfg2.set("region", "eu-west"));
    });
    println!("config: 4 readers drained, region={:?}", cfg.get("region"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_transfer_conserves_total() {
        let bank = Bank::new(&[100, 200, 300]);
        assert!(bank.transfer_ordered(0, 1, 50));
        assert!(bank.transfer_ordered(2, 0, 300));
        assert!(!bank.transfer_ordered(0, 1, 10_000)); // insufficient: no change
        assert_eq!(bank.total(), 600);
        assert_eq!(bank.balance(0), 350);
    }

    #[test]
    fn try_transfer_conserves_total() {
        let bank = Bank::new(&[100, 100]);
        // Opposite directions concurrently — the classic deadlock pair.
        thread::scope(|s| {
            for _ in 0..2 {
                let b = &bank;
                s.spawn(move || {
                    for _ in 0..200 {
                        let mut done = false;
                        while !done {
                            done = b.transfer_try(0, 1, 1) || b.transfer_ordered(1, 0, 1);
                        }
                    }
                });
            }
        });
        assert_eq!(bank.total(), 200);
    }

    #[test]
    fn concurrent_stress_never_creates_or_destroys_money() {
        let bank = Bank::new(&[10_000; 6]);
        thread::scope(|s| {
            for t in 0..6 {
                let b = &bank;
                s.spawn(move || {
                    for i in 0..1_000 {
                        let from = (t + i) % 6;
                        let to = (t + i + 3) % 6;
                        b.transfer_ordered(from, to, 1);
                    }
                });
            }
        });
        assert_eq!(bank.total(), 60_000);
    }

    #[test]
    fn config_reads_are_consistent() {
        let cfg = Config::new();
        cfg.set("k", "v1");
        thread::scope(|s| {
            let c = &cfg;
            s.spawn(move || {
                for i in 0..200 {
                    c.set("k", if i % 2 == 0 { "v1" } else { "v2" });
                }
            });
            for _ in 0..3 {
                let c = &cfg;
                s.spawn(move || {
                    for _ in 0..600 {
                        let v = c.get("k").unwrap();
                        assert!(v == "v1" || v == "v2", "torn value: {v}");
                    }
                });
            }
        });
    }
}
