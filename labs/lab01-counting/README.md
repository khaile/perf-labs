# Lab 01 – Counting: Why Isn't It Trivial?

**Book:** Ch. 5 (Counting), with vocabulary from Ch. 2.4, Ch. 3.2, Ch. 4.3, Ch. 8.

## Run

```sh
cargo run -p lab01-counting --release
cargo test -p lab01-counting
```

## What's here

Four implementations of "add up to N across threads", in the order the
book presents them (Statistical Counters, §5.2):

| #   | Function                 | Sharing                                    | Exact?                |
| --- | ------------------------ | ------------------------------------------ | --------------------- |
| 1   | `count_with_mutex_each`  | one `Mutex<u64>`, locked per increment     | yes                   |
| 1b  | `count_with_mutex_batch` | one `Mutex<u64>`, locked once per thread   | yes                   |
| 2   | `count_with_atomic`      | one `AtomicU64::fetch_add`                 | yes                   |
| 3   | `count_with_load_store`  | one `AtomicU64`, separate load/store       | **no – lost updates** |
| 4   | `count_with_partials`    | nothing shared; partials returned by value | yes                   |

Version 3 is the heart of §5.1: _Why isn't concurrent counting trivial?_
A `fetch_add` is one indivisible hardware read-modify-write; a manual
load/add/store is three steps, and two threads interleave them so one
increment overwrites the other. In C with a plain `u64` that is a data
race (UB). In Rust the three steps here are each atomic, so the behavior
is defined – it just loses counts. The borrow checker will not even let
you share a plain `u64` mutably across `thread::scope` threads: you must
choose Mutex, atomic, channel, or ownership. That forced choice is the
Rust payoff of §4.3.7/§2.4.7 ("How do languages assist?").

Version 4 is the book's §5.2.3/§5.2.4 direction and Ch. 8's lesson:
**ownership partitioning beats synchronization**. `thread::scope` lets
each thread borrow nothing mutable at all, compute locally, and return a
`u64` by value through the `JoinHandle`.

## Experiments

1. Run with `--release`, note the ordering of the five timings. Now set
   `per_thread = 2_000_000` and re-run. The per-increment mutex falls
   furthest behind. Why doesn't the batched mutex scale either – what
   fraction of its runtime is serialized?
2. Disable the `spin_loop()` in version 3. Does the lost-update count
   change? What does that tell you about race _windows_ vs. race
   _possibility_ (tie-in to Lab 09's exhaustive interleaving search)?
3. Make version 3 "eventually consistent" (§5.2.4): read a slightly
   stale total and accept error bars. Where would that be acceptable –
   and what breaks if increments are _decrements toward a limit_
   (§5.3–5.4, Lab 10's per-shard counters)?
4. Convert version 4 to per-thread `thread_local!` counters that are
   summed lazily. Compare API ergonomics vs. returning partials.

## Pitfalls

- `count_with_mutex_batch` is exact but is **not** a parallel counter; it
  is a sequential counter with extra steps. Measurement exposes this.
- `Ordering::Relaxed` is correct _here_ because `fetch_add` is a single
  RMW – ordering only matters when an atomic publishes _other_ data
  (Lab 07). Relaxed is not "unsafe", it is "no cross-variable guarantees".
- Scoped threads that panic propagate via `join().unwrap()`; the mutex
  would be poisoned. Version 1's `.lock().unwrap()` makes that loud.

## Quick quiz

1. Why can version 3 never return _more_ than the expected total?
2. Which versions remain correct if the counter must be readable
   _mid-run_ by other threads?

<details><summary>Answers</summary>

1. Every store writes (some previously observed value)+1, and observed
   values only ever equal a count of stores that happened... stores can
   only replay or advance a previously seen total, never invent
   increments that didn't execute a store. Lost updates erase, never add.
2. Versions 1, 1b (batched only at its final add), 2, and 3 (approximately).
   Version 4's partials are invisible until join – the §5.2 trade-off
   between contention and read freshness.

</details>
