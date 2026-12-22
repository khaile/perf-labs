# Lab 10 – Capstone: A Sharded Key-Value Store

**Book:** Ch. 13 (Putting It All Together), drawing on Ch. 5, 6, 9, 11.

## Run

```sh
cargo run -p lab10-capstone-kv --release
cargo test -p lab10-capstone-kv
```

## What's here

`ShardedKv` is deliberately small but structurally complete – every
decision is one from an earlier lab:

| Design choice                                 | Lab   | Book                       |
| --------------------------------------------- | ----- | -------------------------- |
| 16 shards, FNV-1a routing, lock per shard     | 03/04 | §6.3 data partitioning     |
| Per-shard `AtomicU64` op counters (Relaxed)   | 01/02 | §5.2 statistical counters  |
| `remove` tombstones + queues deferred cleanup | 05    | Ch. 9 deferred processing  |
| Generation-stamped cleanup jobs               | 05/09 | Ch. 9 + validation mindset |
| Exact hot-key assertions under contention     | 09    | §11.3 invariants           |

### The deferred-delete race (the interesting bug)

`remove("k")` enqueues "physically erase k later". If `put("k", 2)`
revives the key before compaction runs, the queued job is stale – and
erasing on its say-so would delete live data. The fix timestamps each
removal with a generation number: the job erases only if the key is
still tombstoned at _that_ generation. `put`/`incr` clear the
tombstone, implicitly invalidating the job. The test
`revived_key_survives_stale_cleanup` pins this down.

This is the same shape as epoch-based reclamation in Lab 06/08:
everything deferred must carry proof that the world hasn't moved on.

### Exact vs. approximate, on purpose

- `incr("hot", 1)` is **exact** under 8-thread contention: the shard
  lock makes the read-modify-write atomic w.r.t. other shard users.
- `total_ops()` is **approximate telemetry** (§5.2): Relaxed per-shard
  counters, summed opportunistically. Mid-flight it can lag in-flight
  ops; after joining it is exact here. If you needed exact _live_
  totals you'd sum under locks (Lab 09's snapshot) – and pay for it.

Knowing which numbers in your system are invariants and which are
statistics is §5.5's whole discussion, applied.

## Experiments

1. Remove the generation check in `compact`. Watch
   `revived_key_survives_stale_cleanup` fail. Restore it. That test is
   your regression oracle for the race.
2. Add a `get` fastpath with `try_read`-style snapshot (Lab 06):
   clone the value out under the shard lock is already brief – what
   would RCU publication buy here, and at what writer cost?
3. Shard count sweep: 1, 16, 256. Measure hot-key contention vs.
   memory overhead. (§6.3.5 granularity, empirically.)
4. Extend `remove` to multi-key transactions: lock shards in index
   order (Lab 04) or deadlock. Bound it with `try_lock` + fallback.
5. Feed `compact()` from a background thread fed by the pending queue
   (Lab 05 pool) instead of caller-driven draining. What backpressure
   does an unbounded pending queue need?

## Pitfalls

- Hash routing distributes _load_, not correctness: the shard lock is
  the correctness mechanism; the hash is a performance hint.
- Tombstones are deferred debt: logical size shrinks immediately,
  physical size only at compaction. Alert on the gap, not just size.
- `logical_len` locks every shard sequentially – fine for telemetry,
  never put it on a hot path (Lab 04's snapshot cost).

## Quick quiz

1. Why does a stale cleanup job not erase a revived key?
2. `total_ops` can under-read mid-flight. `incr` cannot lose counts.
   Why the difference?

<details><summary>Answers</summary>

1. The job carries the removal's generation. Revival cleared the
   tombstone (generation no longer matches), so `compact` skips the
   erase. Proof-carrying deferral (§9's grace period, Lab 05/06).
2. `incr` does its increment _inside_ the shard lock – the lock is
   the atomicity. `total_ops` reads Relaxed counters locklessly
   while other threads are between incrementing the counter and
   finishing their op; the sum is a sample of a moving system, i.e.
   statistics (§5.2), not an invariant (§11).

</details>

---

**You have reached the end of the lab sequence.** Natural next steps:
`loom` for Lab 09's model at real-code scale, `crossbeam-epoch` /
`arc-swap` for Labs 06/08 in production form, `sharded-slab` /
`dashmap` for a battle-tested Lab 10, and the book's Ch. 16–18 for
where the field argued it was all heading.
