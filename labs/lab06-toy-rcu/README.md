# Lab 06 – Toy RCU: Snapshot Reads and Deferred Reclamation

**Book:** Ch. 9 (Deferred Processing), Ch. 14 (Advanced Synchronization), Appendix B (Toy RCU Implementations).

## Run

```sh
cargo run -p lab06-toy-rcu --release
cargo test -p lab06-toy-rcu
```

## What's here

Kernel RCU trades writer cost for reader freedom: readers never lock,
writers wait out a grace period before freeing. This lab builds that
shape with safe Rust primitives:

| Kernel RCU concept                                  | Here                                                                  |
| --------------------------------------------------- | --------------------------------------------------------------------- |
| `rcu_read_lock()` … data walk … `rcu_read_unlock()` | clone `Arc` snapshot, drop the `RwLock` guard, read the immutable map |
| publish new version (store + `smp_wmb`)             | swap `Arc` under the write lock                                       |
| `kfree_rcu` / `call_rcu` deferred free              | retired list + `Arc::strong_count` check in `reclaim()`               |
| grace period detection                              | "strong_count == 1 ⇒ only the retired list references it"             |
| epoch / generation                                  | `epoch` counter, bumped per publish                                   |

The key move is in `get`: the read lock is held only long enough to
clone the `Arc`. After that the reader touches an immutable
`HashMap` in shared ownership – no lock, no tearing, no use-after-free,
because `Arc` keeps the allocation alive exactly as long as any reader
references it. That is the grace period, proven by the type system
instead of by quiescent-state tracking.

## What this is _not_

- **Publication still locks briefly.** Kernel RCU publishes with a
  single pointer store plus barrier; readers locklessly dereference.
  The production Rust equivalent is `arc-swap`, which does the lockfree
  pointer swap with unsafe internals. Try it as the stretch exercise.
- **Writes copy the whole map.** Real RCU updates one node and
  publishes a slightly different structure. Copy-on-write whole-map
  here is a teaching simplification (Appendix B does the same in C).
- **Many retired epochs accumulate** until `reclaim()` runs. Readers
  that pin snapshots forever (or clone them in a loop and leak) delay
  reclamation indefinitely – the same failure mode as a CPU that never
  enters the kernel in QSBR-based RCU (§9.4.6).

## Experiments

1. Hold a snapshot across many writes, call `reclaim()`, watch it
   return 0 forever. What production rule does this correspond to?
2. Replace the `RwLock<Arc<…>>` with `arc-swap::ArcSwap` (add the
   crate in a scratch copy). Readers become fully lockfree – measure
   the contention difference under 8 reader threads with `perf`-style
   repetitions of `main`.
3. Feed retired snapshots into Lab 05's `GraceQueue` instead of
   counting strong refs: free only from the deferred callback.
   Compare semantics when a reader is _slow_ vs _stuck_.
4. The book's toy RCUs (§App. B.1–B.3) progress from locking to
   per-CPU counters to QSBR. Map each onto what `Arc` gives you for
   free, and what it does not (memory reclamation timing).

## Pitfalls

- `snapshot()` clones are cheap (refcount bump), but that bump is an
  atomic RMW on a shared cache line – under extreme reader counts it
  is the new bottleneck. Kernel RCU readers touch no shared writable
  state at all. Know which regime you are in.
- `strong_count` is a _hint_, not a proof, if other `Arc`s exist
  outside the retired list (the tests carefully account for theirs).
  Production reclamation (`crossbeam-epoch`) tracks participants
  explicitly instead.
- Writers serialize on `write_lock`; two `put`s cannot race the
  copy-publish sequence. Reader monotonicity depends on it.

## Quick quiz

1. A reader holds a snapshot `Arc`. The writer publishes three new
   versions. Why is the reader's memory still valid?
2. Why does `reclaim()` return 0 while any snapshot is pinned, even
   though the retired list no longer publishes it?

<details><summary>Answers</summary>

1. `Arc` ownership is shared: the allocation lives while _any_ clone
   exists. Publication changes which snapshot _new_ readers get;
   existing clones keep the old epoch alive – grace period by
   refcount.
2. Because reclamation must wait for the grace period to end. The
   retired entry's `Arc` is one reference; the pinned snapshot is
   another (`strong_count > 1`), and freeing would pull memory from
   under a live reader – the exact bug RCU exists to prevent.

</details>
