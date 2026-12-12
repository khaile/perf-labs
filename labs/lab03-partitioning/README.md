# Lab 03 – Partitioning and Synchronization Design

**Book:** Ch. 6 (§6.1 exercises, §6.3 granularity, §6.4 parallel fastpath).

## Run

```sh
cargo run -p lab03-partitioning --release
cargo test -p lab03-partitioning
```

## What's here

Three answers to "how do threads avoid stepping on each other?", in
increasing order of synchronization:

### A. Data ownership (§6.3.4) – no locks

`double_in_place` splits a `Vec<i64>` with `chunks_mut`. The borrow
checker proves the chunks are disjoint, so each scoped thread mutates
its own slice while the others run. This is *static partitioning*:
the program, not a protocol, decides who touches what.

### B. Double-ended work queue (§6.1.2, §6.4.1)

`process_deque` puts all items in one `Mutex<VecDeque<_>>`. Workers pop
from the front or back (deque stealing, like the book's exercise) but
hold the lock **only for the pop** – processing happens unlocked. That
brief critical section guarding just the hand-off is the book's
"parallel fastpath": the common case never blocks on others' work.

### C. Dining philosophers (§6.1.1)

Five philosophers, five chopstick mutexes. Eating requires *two*
locks, which is where deadlock (circular wait) lives. The fix used
here: **always acquire in increasing global index order** – the last
philosopher takes chopstick 0 before chopstick 4. A wait cycle would
need indices to increase all the way around the table and wrap below
the start: impossible. This is the same total-order trick Lab 04 uses
for bank transfers.

## Experiments

1. In C, replace ordering with "left chopstick first, always". It
   deadlocks. In Rust, try it (swap the `if seat < next` arms) and run
   `cargo test` with a timeout – the test hangs. `timeout 5 cargo test`
   and observe. Then restore ordering. *Never* ship the unordered
   version, even to "see if it happens".
2. In B, make every worker pop_front only. Correctness is unchanged;
   throughput under uneven item costs is not. Add a fake cost
   (`spin_loop` proportional to value) and watch tail latency.
3. In A, shrink `chunks_mut(1024)` to `chunks_mut(64)` on a huge input
   and watch spawn overhead dominate. Static partitioning needs the
   chunk size ≫ per-thread sync cost (§6.3.5 granularity).

## Pitfalls

- `chunks_mut` needs the *length known up front* and roughly uniform
  work – it is data partitioning, not work partitioning (B). Choosing
  between them is §6.1's whole discussion.
- Locking order must be a *global* rule every thread obeys. One
  disordered path reintroduces the cycle. In real code, put the rule
  in one function (`dine`, `transfer`) and never lock raw pairs at
  call sites.
- Philosophers holding both guards is fine in Rust because guards are
  RAII: drop order at scope end releases in reverse – no `unlock`
  forgotten on an early-return path.

## Quick quiz

1. Why can't `chunks_mut` sections race, even though the threads run
   truly in parallel?
2. In B, why is it safe to process items *after* releasing the lock?

<details><summary>Answers</summary>

1. `chunks_mut` yields `&mut [i64]` pieces that the type system proves
   disjoint, and `thread::scope` only lets a thread borrow its own
   piece. Aliasing `&mut` references are unrepresentable – ownership
   replaces runtime exclusion.
2. The pop under lock transfers unique ownership of that item out of
   the queue; once popped it exists in exactly one worker's `mine`
   Vec. The critical section protects the *queue's* invariant, not
   the item's processing, which is private by then.

</details>
