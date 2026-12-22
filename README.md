# Practical Labs for _Is Parallel Programming Hard, And, If So, What Can You Do About It?_

Hands-on Rust labs based on Paul E. McKenney's [**perfbook**](https://kernel.org/pub/linux/kernel/people/paulmck/perfbook/perfbook.2026.06.21a.pdf). The book is a deep dive into the theory and practice of parallel programming, with a focus on performance and correctness.

The book's examples are in C (POSIX threads, GCC/C11 atomics, kernel RCU).
These labs translate the same ideas into idiomatic, safe Rust – **std only,
no external crates** in the code itself – so every lab builds offline with
a stock toolchain. (Labs 11 and 12 additionally integrate external
verifiers – Google's Anneal and Verus – as _external, optional_ tools;
their kernels are std-only Rust.)

```sh
cargo test --workspace          # run every lab's tests
cargo run  -p lab01-counting --release
cargo run  -p lab05-deferred-work --release
```

> Use `--release` for any timing/benchmark output. Debug builds distort
> lock and atomic costs badly – the book makes the same point about
> measuring synchronization overhead under a debugger (Ch. 3, Ch. 11).

**Requirements:** Rust **1.100.1** (pinned in `rust-toolchain.toml`), edition **2024**.
Shared settings live once in the root workspace manifest –

```toml
# Cargo.toml (workspace root)
[workspace]
resolver = "3"
# …members = [ … ]…

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.100.1"
```

– and every lab crate inherits them instead of repeating values:

```toml
# labs/lab01-counting/Cargo.toml (likewise all members)
[package]
name = "lab01-counting"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
```

Bump the edition or toolchain in exactly one place and every lab follows.

## Lab map

| Lab                                                      | Topic                                                                              | Book chapters | Core Rust tools                                                                                     |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------- | ------------- | --------------------------------------------------------------------------------------------------- |
| [01 Counting](labs/lab01-counting)                       | Why counting races; mutex vs. atomic vs. partitioned counters                      | 2, 4, 5, 8    | `thread::scope`, `Mutex`, `AtomicU64`, ownership of partial sums                                    |
| [02 False sharing](labs/lab02-false-sharing)             | Cache lines, padded vs. packed counters                                            | 3, 5          | `#[repr(align(64))]`, scoped threads                                                                |
| [03 Partitioning](labs/lab03-partitioning)               | Disjoint data, double-ended work queue, dining philosophers                        | 6             | `chunks_mut`, `VecDeque`, lock ordering                                                             |
| [04 Locking](labs/lab04-locking)                         | Lock ordering, `try_lock` backoff, read-mostly `RwLock` fastpath                   | 6.4, 7        | `Mutex`, `try_lock`, `RwLock`                                                                       |
| [05 Deferred work](labs/lab05-deferred-work)             | Thread pool, work queues, callbacks deferred past a grace period                   | 9             | `mpsc`, `Box<dyn FnOnce>`                                                                           |
| [06 Toy RCU](labs/lab06-toy-rcu)                         | Snapshot reads, copy-on-write publish, deferred reclamation                        | 9, 14, App. B | `Arc`, `RwLock`, epochs                                                                             |
| [07 Memory ordering](labs/lab07-memory-ordering)         | Message passing, store buffering, fences, a seqlock                                | 14, 15        | `Ordering::{Relaxed, Acquire, Release, SeqCst}`, `UnsafeCell`-free seqlock over atomics             |
| [08 Lock-free stack](labs/lab08-lockfree-stack)          | Treiber stack, CAS loops, ABA, deferred reclamation of nodes                       | 10, 14        | `AtomicPtr`, unsafe publication                                                                     |
| [09 Validation](labs/lab09-validation)                   | Stress tests with invariants, deterministic replay, exhaustive interleaving search | 11, 12        | xorshift RNG, BFS over thread interleavings                                                         |
| [10 Capstone KV](labs/lab10-capstone-kv)                 | Sharded map + per-shard counters + deferred tombstone cleanup                      | 13 (all)      | sharding, `Mutex<HashMap>`, generation-stamped cleanup queue                                        |
| [11 Anneal verification](labs/lab11-anneal-verification) | Machine-checked safety proofs for scalar kernels lifted from Labs 01/04/09/10      | 12            | [Google Anneal](https://github.com/google/anneal) (Lean 4), `scripts/anneal-verify.sh`              |
| [12 Verus verification](labs/lab12-verus-verification)   | Deductive proofs of functional specs: contracts, bit-vectors, loop invariants      | 12            | [Verus](https://github.com/verus-lang/verus), `requires`/`ensures`, `by (bit_vector)`, proof lemmas |

Chapters 16–18 (ease of use, conflicting futures, retrospective) and the
Q&A appendix are discussion material; Lab 09's README links the validation
ideas forward to tools like `loom` if you want model checking beyond the
hand-rolled enumerator here. Lab 11 takes Ch. 12 literally: the same
kernels, machine-checked with Anneal (Linux-only capture in the alpha;
see its README for what is – and is not – proved). Lab 12 is the
SMT-deductive counterpart: contracts, bit-vector reasoning and a loop
invariant, proved in Verus and checked against the plain-Rust twin that
`cargo test` runs.

## Suggested path (about six weeks, one lab per week half)

1. **Week 1 – foundations:** Lab 01, then Lab 02. Read book Ch. 2–5.
2. **Week 2 – design:** Lab 03, Lab 04. Read Ch. 6–8.
3. **Week 3 – deferral & RCU:** Lab 05, Lab 06. Read Ch. 9 and Appendix B.
4. **Week 4 – data structures:** Lab 08. Read Ch. 10.
5. **Week 5 – ordering:** Lab 07. Read Ch. 14–15 and Appendix C slowly.
6. **Week 6 – proof & integration:** Lab 09, then Lab 10, then Lab 11
   (Anneal; needs a Linux host/container for capture), then Lab 12
   (Verus; the script downloads a pinned release). Read Ch. 11–13.

Each lab README follows the same rhythm: book reference → what's running →
run it → experiments to try → pitfalls → quick quiz (answers hidden at the
bottom of the file).

## C/POSIX → Rust cheat sheet

| Book (C)                                              | Rust (std)                                          | Note                                                                                       |
| ----------------------------------------------------- | --------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `pthread_create` / join                               | `std::thread::spawn`, `std::thread::scope`          | Scoped threads borrow stack data safely – three lifetimes checked instead of raw pointers. |
| `pthread_mutex_t`                                     | `std::sync::Mutex`                                  | Poisoning on panic; `.unwrap()` surfaces it.                                               |
| `pthread_rwlock_t`                                    | `std::sync::RwLock`                                 | Writer starvation / preference is platform-dependent.                                      |
| GCC `__atomic_*`, C11 `<stdatomic.h>`                 | `std::sync::atomic::*`                              | `fetch_add`, `compare_exchange`, `Ordering`.                                               |
| `thread_local` / per-CPU vars                         | argument-passing partials, sharded `Vec<AtomicU64>` | Returning owned partial sums (Lab 01) is the idiomatic shape.                              |
| RCU (`rcu_read_lock`, `synchronize_rcu`, `kfree_rcu`) | `Arc` snapshots, `crossbeam-epoch` (optional)       | Lab 06 builds the toy version from `Arc` alone.                                            |
| `call_rcu` deferred callbacks                         | cleanup queues drained at a grace point             | Lab 05 and Lab 10.                                                                         |
| condition variables                                   | `std::sync::Condvar`, `mpsc` channels               | Lab 08's queue contrast, Lab 05's pool.                                                    |
| memory barriers `smp_mb()` etc.                       | `Ordering` + `std::sync::atomic::fence`             | Lab 07.                                                                                    |

## Ground rules

- **Safe Rust has no data races.** Code that would race on plain `u64`s in C
  simply does not compile here – the compiler forces you to pick a
  synchronization story (lock, atomic, ownership, channel). Where the book
  shows a plain shared counter losing updates, Lab 01 reproduces the _lost
  update_ with separate atomic load/store steps, which is defined behavior.
- **Unsafe code appears only in Lab 08** (the lock-free stack), is fenced
  with `// SAFETY:` comments, and never frees a node another thread may
  still dereference – exactly the book's deferred-reclamation lesson.
- **Anneal (Lab 11) is alpha and Linux-only for capture.** Its receipts
  disclose scope, assumptions, and taint; treat a pass as strong
  bug-finding evidence, not a production soundness guarantee – upstream
  says the same. Nothing in Labs 01–10 depends on it.
- **Verus (Lab 12) is external and optional too.** Its annotated copy
  lives in `verus/kernels.rs` outside the Cargo workspace, and
  `scripts/verus-verify.sh` downloads a pinned release. `cargo test`
  still builds the plain-Rust twin with a stock toolchain; the lab
  README is explicit about the drift risk and about what SMT proofs do
  (and do not) cover.
- **Tests are bounded.** Stress loops have fixed iteration counts so
  `cargo test` finishes in seconds. Benchmarks print numbers but never
  assert on wall-clock time (that would be flaky everywhere).
- Timing numbers from the labs are for comparison on _your_ machine;
  re-run with `--release` several times and take the minimum.

## Building one lab standalone

Labs are independent workspace members (each duplicates its small harness –
deliberate, so you can copy a lab into its own repo). You can also build a
single file directly:

```sh
cd labs/lab01-counting && cargo test && cargo run --release
```
