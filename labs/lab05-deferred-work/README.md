# Lab 05 – Deferred Processing: Work Queues and Grace Periods

**Book:** Ch. 9 (Deferred Processing) – work queues §9.6, RCU callbacks §9.3–9.5.

## Run

```sh
cargo run -p lab05-deferred-work --release
cargo test -p lab05-deferred-work
```

## What's here

### A. Thread pool

`ThreadPool` is the book's work queue in miniature: a shared `mpsc`
receiver behind a `Mutex`, one thread per worker, `Box<dyn FnOnce>`
jobs. Three details worth noticing:

- Workers hold the receiver lock only while blocked in `recv`, never
  while executing a job – the lock protects the *hand-off*, not the work.
- Shutdown is channel closure: dropping the sender makes every
  `recv` return `Err` after the queue drains, and `Drop` joins all
  workers. **No job is lost or left running after the pool is gone** –
  the test asserts the counter reaches exactly 500 after `drop`.
- Jobs are `FnOnce`, so each can capture owned state (an `Arc` counter,
  a `Vec` slot) and move it into the worker – Ch. 8 ownership again.

### B. Grace-period callbacks

`GraceQueue` models `call_rcu`: `defer(f)` schedules a callback, but it
runs only when the active-reader set is empty – i.e. after a *grace
period* during which every reader that could touch the old object has
finished. `reader_exit` of the last reader triggers the run.

In the kernel the "has everyone quiesced?" check is distributed and
clever (QSBR, per-CPU counters; §9.4). Here it is a `HashSet` because
the lab wants the *shape* visible: scheduling ≠ execution, and the
delay is what makes reclamation safe.

## Experiments

1. Submit jobs that sleep varying amounts. Watch the pool's queue
   semantics: is it FIFO? LIFO-by-steal? What would you change for a
   CPU-bound batch (Lab 03B) vs. latency-sensitive handlers?
2. Make `GraceQueue` take a *snapshot* of readers at `defer` time
   rather than "whoever is active now". Which semantics match kernel
   RCU (callbacks must wait only for readers active at defer time)?
3. Chain deferrals: a callback that itself calls `defer`. Deadlock?
   Reordering? Kernel RCU has rules here too (§9.5) – find them in the
   book and compare with what your queue does.
4. Combine with Lab 06: retire an old map snapshot into this queue;
   free it only from the callback. Congratulations, you built
   `kfree_rcu`.

## Pitfalls

- `mpsc::Receiver` is single-consumer; the `Arc<Mutex<Receiver>>`
  wrapper is the standard std-only trick. (Multi-consumer channels
  are what `crossbeam-channel` is for.)
- A panicking job kills its worker thread. In production pools either
  `catch_unwind` per job or supervise and respawn. The book's
  validation chapter (§11) is blunt about silent thread death.
- `run_ready` collecting into a `Vec` first matters: running callbacks
  while holding the pending lock would deadlock the moment a callback
  calls `defer`.

## Quick quiz

1. Why can a deferred callback not simply run immediately under the mutex?
2. What guarantees "exactly once" for pool jobs?

<details><summary>Answers</summary>

1. Immediate execution defeats the deferral: the callback exists to
   wait until readers who *might* reference the retired object are
   gone. Running early reintroduces the use-after-free the grace
   period exists to prevent (§9.2).
2. Each `send` enqueues one `Box<dyn FnOnce>`; `recv` hands that box to
   exactly one worker; calling a `FnOnce` consumes it. Ownership
   makes duplication unrepresentable.

</details>
