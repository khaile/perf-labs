# Lab 04 – Locking, Ordering, and the Parallel Fastpath

**Book:** Ch. 7 (Locking), §6.4.1 (reader/writer fastpath), §6.3.5 (granularity costs).

## Run

```sh
cargo run -p lab04-locking --release
cargo test -p lab04-locking
```

## What's here

### Two deadlock-free transfer strategies

`Bank::transfer_ordered` always locks the **lower account index first**.
Deadlock needs a cycle in the wait-for graph; a global acquisition
order makes "holding A while waiting for B, with B < A" impossible, so
no cycle can form. Deterministic, but a thread *blocks* holding its
first lock.

`Bank::transfer_try` never blocks: grab both locks or release and
retry. No one ever waits while holding, so no cycle either – but now
progress is probabilistic. Under heavy contention threads can
*livelock* (retry forever, collide forever). The bound of 1,000
attempts plus fallback to ordered locking is the standard hybrid; the
book discusses the same trade under "locking" performance hazards.

The C version asks you to reproduce the deadlock by locking in
argument order. In Rust you *can* write it – and hang. Try it in a
scratch copy with a timeout, then delete it: the lab's point is the
fix, not the hang.

### `RwLock` read fastpath

`Config::get` takes a read lock (many in parallel); `set` takes the
write lock (exclusive). For read-mostly data this is §6.4.1's recipe:
the common case (readers) never serializes. Two Rust-specific traps:

- **No upgrade:** holding a read guard and asking for `write()` on the
  same thread self-deadlocks (the write waits for your own read).
  Clone the value out, drop the read guard, then write – exactly what
  `get` does.
- **Platform variance:** whether readers or writers win contention is
  documented as implementation-defined for `std::RwLock`. If writer
  starvation matters, `parking_lot`'s fair `RwLock` is the usual step.

## Experiments

1. In the stress test, bias every thread to transfer from account 0.
   Watch `transfer_try`'s retry count (instrument it) vs. ordered.
   Where does livelock risk appear?
2. Replace `RwLock` with `Mutex` in `Config` and re-time 8 readers.
   When does the RwLock actually win? (Reads must be short and
   numerous; a long read critical section erases the benefit.)
3. Poison a mutex: panic inside a thread while holding a guard, then
   lock from main. Observe the `Err(PoisonError)`. Why is panicking
   loudly the *safe* default here (Ch. 11's "fail stop")?

## Pitfalls

- Guards are values: `let _g = lock()` that is never used still drops
  at scope end, but `let _ = lock()` drops *immediately*. Holding-time
  bugs in Rust are usually one underscore away from locking bugs.
- `try_lock` failure includes *poisoned* – distinguish contention from
  poisoning before retrying in production code.
- Lock ordering is a protocol, not a hint: document it at the type
  (`Bank`'s doc comment) and enforce it in one place.

## Quick quiz

1. Why does ordered locking prevent deadlock even though threads still
   block?
2. Why is try-lock + backoff not strictly better than ordered locking?

<details><summary>Answers</summary>

1. Blocking edges only ever point from a held lock to a higher-indexed
   lock. A cycle needs strictly increasing indices that wrap to the
   start – impossible. No cycle ⇒ no deadlock (the book's wait-for
   graph argument, §7).
2. It trades blocking for progress risk: unlucky schedules can starve
   a thread indefinitely, and the retry loop burns CPU. Ordered
   locking's progress is guaranteed by lock fairness assumptions, at
   the cost of convoying behind a holder.

</details>
