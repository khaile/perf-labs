//! Lab 09 – Validation (perfbook Ch. 11; formal methods bridge Ch. 12).
//!
//! Two complementary techniques from the book's validation toolbox:
//!
//!  A. Stress testing with an invariant + deterministic replay.
//!     Concurrent transfers must conserve the total at *every instant*
//!     (a reader locking all accounts in order checks this), and the
//!     final balances must equal a sequential replay of the recorded
//!     operations. Seeded per-thread RNGs make any failure reproducible:
//!     same seeds, same op streams, every run (Ch. 11.4's "record it
//!     exactly or it didn't happen").
//!
//!  B. Exhaustive interleaving search for tiny models (Ch. 12-lite).
//!     Two threads each do N load/add/store increments. Instead of
//!     running them and hoping, BFS over *every* interleaving computes
//!     the exact set of reachable final values – proof for the model,
//!     not a sample. The atomic fetch_add model reaches exactly one
//!     value. This is hand-rolled model checking; `loom` does the
//!     general version over real Rust code (see README).

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

// --- A. Bank under stress --------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Op {
    from: usize,
    to: usize,
    amt: i64,
}

/// xorshift64* – tiny, fast, seedable. Deterministic per thread.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

fn gen_ops(seed: u64, count: usize, n_accounts: usize) -> Vec<Op> {
    let mut rng = Rng(seed);
    (0..count)
        .map(|_| Op {
            from: rng.below(n_accounts as u64) as usize,
            to: rng.below(n_accounts as u64) as usize,
            amt: 1 + rng.below(10) as i64,
        })
        .filter(|op| op.from != op.to)
        .collect()
}

struct Bank {
    accounts: Vec<Mutex<i64>>,
}

impl Bank {
    fn new(opening: &[i64]) -> Self {
        Self {
            accounts: opening.iter().map(|&b| Mutex::new(b)).collect(),
        }
    }

    fn transfer(&self, op: Op) -> bool {
        let (first, second) = if op.from < op.to {
            (&self.accounts[op.from], &self.accounts[op.to])
        } else {
            (&self.accounts[op.to], &self.accounts[op.from])
        };
        let mut g1 = first.lock().unwrap();
        let mut g2 = second.lock().unwrap();
        let (src, dst) = if op.from < op.to {
            (&mut *g1, &mut *g2)
        } else {
            (&mut *g2, &mut *g1)
        };
        if *src < op.amt {
            return false;
        }
        *src -= op.amt;
        *dst += op.amt;
        true
    }

    /// Lock everything in index order → consistent snapshot of the total.
    /// (Locking accounts one at a time here would observe mid-transfer
    /// states and report false violations – a classic test bug.)
    fn total_snapshot(&self) -> i64 {
        let guards: Vec<_> = self.accounts.iter().map(|a| a.lock().unwrap()).collect();
        guards.iter().fold(0i64, |acc, g| acc + **g)
    }

    fn balances(&self) -> Vec<i64> {
        self.accounts.iter().map(|a| *a.lock().unwrap()).collect()
    }
}

fn apply_op(model: &mut [i64], op: Op) -> bool {
    if model[op.from] < op.amt {
        return false;
    }
    model[op.from] -= op.amt;
    model[op.to] += op.amt;
    true
}

/// Run the workload; return (final balances, replayed balances,
/// number of invariant violations the reader observed).
fn run_workload(
    n_threads: usize,
    opening: &[i64],
    ops_per_thread: usize,
) -> (Vec<i64>, Vec<i64>, usize) {
    let bank = Bank::new(opening);
    let done = AtomicBool::new(false);
    let violations = Mutex::new(0usize);
    let expected_total: i64 = opening.iter().sum();

    thread::scope(|s| {
        // Invariant reader: total must never differ from the opening sum.
        let reader = s.spawn(|| {
            let mut seen = 0usize;
            while !done.load(Ordering::Relaxed) {
                if bank.total_snapshot() != expected_total {
                    *violations.lock().unwrap() += 1;
                }
                seen += 1;
            }
            seen
        });

        let mut workers = Vec::new();
        for t in 0..n_threads {
            let bank = &bank;
            workers.push(s.spawn(move || {
                // ~120k worst-case outflow from any one account across
                // the test < 1_000_000 opening, so no transfer can fail
                // in any interleaving (order independence – see README).
                let ops = gen_ops(
                    0x9E37_79B9 + t as u64 * 65_537,
                    ops_per_thread,
                    opening.len(),
                );
                for op in &ops {
                    assert!(bank.transfer(*op), "transfer failed unexpectedly: {op:?}");
                }
                ops
            }));
        }

        let mut all_ops: Vec<Op> = Vec::new();
        for h in workers {
            all_ops.extend(h.join().unwrap());
        }
        done.store(true, Ordering::Relaxed);
        let _reader_iters = reader.join().unwrap();

        // Deterministic replay: transfers on sufficient funds commute,
        // so sequential replay of the recorded stream must match exactly.
        let mut model = opening.to_vec();
        for op in &all_ops {
            assert!(apply_op(&mut model, *op));
        }
        (bank.balances(), model, *violations.lock().unwrap())
    })
}

// --- B. Exhaustive interleavings -------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ModelState {
    pc: [usize; 2], // per-thread program counter (3 steps per increment)
    reg: [u64; 2],  // per-thread local register
    mem: u64,       // shared counter
}

/// All final values reachable by two threads doing `increments` each of
/// load/reg+=1/store, over every possible interleaving.
fn reachable_finals_load_store(increments: usize) -> BTreeSet<u64> {
    let total_pc = increments * 3;
    let start = ModelState {
        pc: [0, 0],
        reg: [0, 0],
        mem: 0,
    };
    let mut visited: HashSet<ModelState> = HashSet::from([start]);
    let mut queue: VecDeque<ModelState> = VecDeque::from([start]);
    let mut finals = BTreeSet::new();
    while let Some(st) = queue.pop_front() {
        if st.pc == [total_pc, total_pc] {
            finals.insert(st.mem);
            continue;
        }
        for t in 0..2 {
            if st.pc[t] >= total_pc {
                continue;
            }
            let mut next = st;
            match st.pc[t] % 3 {
                0 => next.reg[t] = st.mem,        // load
                1 => next.reg[t] = st.reg[t] + 1, // local add
                _ => next.mem = st.reg[t],        // store
            }
            next.pc[t] += 1;
            if visited.insert(next) {
                queue.push_back(next);
            }
        }
    }
    finals
}

/// Same shape, but each increment is one atomic fetch_add step:
/// the final value is forced, no matter the interleaving.
fn reachable_finals_atomic(increments: usize) -> BTreeSet<u64> {
    let total_pc = increments;
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    struct AState {
        pc: [usize; 2],
        mem: u64,
    }
    let start = AState { pc: [0, 0], mem: 0 };
    let mut visited: HashSet<AState> = HashSet::from([start]);
    let mut queue: VecDeque<AState> = VecDeque::from([start]);
    let mut finals = BTreeSet::new();
    while let Some(st) = queue.pop_front() {
        if st.pc == [total_pc, total_pc] {
            finals.insert(st.mem);
            continue;
        }
        for t in 0..2 {
            if st.pc[t] >= total_pc {
                continue;
            }
            let mut next = st;
            next.mem += 1;
            next.pc[t] += 1;
            if visited.insert(next) {
                queue.push_back(next);
            }
        }
    }
    finals
}

fn main() {
    let opening = [1_000_000i64; 6];
    let (balances, replayed, violations) = run_workload(6, &opening, 2_000);
    println!(
        "stress: violations={violations} balances==replay: {}",
        balances == replayed
    );
    println!("stress: balances={balances:?}");

    println!(
        "model load/store 2x2 finals: {:?}",
        reachable_finals_load_store(2)
    );
    println!(
        "model load/store 3x2 finals: {:?}",
        reachable_finals_load_store(3)
    );
    println!(
        "model atomic     2x2 finals: {:?}",
        reachable_finals_atomic(2)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stress_invariant_and_replay_hold() {
        let opening = [1_000_000i64; 6];
        let (balances, replayed, violations) = run_workload(6, &opening, 2_000);
        assert_eq!(violations, 0, "total changed mid-flight");
        assert_eq!(
            balances, replayed,
            "concurrent result must equal sequential replay"
        );
        assert_eq!(balances.iter().sum::<i64>(), 6_000_000);
    }

    #[test]
    fn load_store_model_loses_updates() {
        // 2 threads x 2 increments: exactly {2, 3, 4} reachable – the
        // missing 1 increment and missing 2 both occur in some schedule.
        assert_eq!(reachable_finals_load_store(2), BTreeSet::from([2, 3, 4]));
    }

    #[test]
    fn atomic_model_is_forced() {
        assert_eq!(reachable_finals_atomic(2), BTreeSet::from([4]));
        assert_eq!(reachable_finals_atomic(5), BTreeSet::from([10]));
    }

    #[test]
    fn load_store_model_three_increments_stays_bounded() {
        let finals = reachable_finals_load_store(3);
        assert!(
            finals.contains(&2),
            "maximally unlucky schedule: {finals:?}"
        );
        assert!(finals.contains(&6), "fully serialized schedule: {finals:?}");
        assert!(
            finals.iter().all(|&v| (2..=6).contains(&v)),
            "out of range: {finals:?}"
        );
    }
}
