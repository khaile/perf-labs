# Lab 02 – False Sharing and Cache Lines

**Book:** Ch. 3.1.7, 3.2.2 (Costs of Operations), applied in Ch. 5.2.2.

## Run

```sh
cargo run -p lab02-false-sharing --release
cargo test -p lab02-false-sharing
```

## What's here

Each thread increments **its own** `AtomicU64` – no logical sharing.
Two layouts:

- **Packed:** `Vec<AtomicU64>`; with 8 counters, all eight sit in one
  64-byte cache line.
- **Padded:** `#[repr(align(64))]` wrapper; one counter per line.

Coherence protocols (MESI and friends) move whole lines between cores in
an exclusive state. A store by thread A invalidates B's copy; B's next
store must fetch the line back. The _data_ is disjoint, the _line_ is
shared – hence "false" sharing. This is the hardware reason the book's
array-based statistical counters (§5.2.2) disappoint until padded or
partitioned by thread (§5.2.3).

Note the bookkeeping: `run_packed`/`run_padded` spawn one scoped thread
per counter and sum at the end, so correctness is layout-independent –
only speed differs. Best-of-3 after a warm-up: single-shot timings lie.

## Experiments

1. Sweep thread counts 1 → 2 → 4 → 8 (edit `main`). At 1 thread the gap
   should nearly vanish; it grows with core count. That signature –
   _slows down as you add independent workers_ – is how you recognize
   false sharing in the wild.
2. On Apple silicon change `align(64)` to `align(128)` and re-measure.
   Line size is a microarchitecture property, not a constant: the
   perfbook's x86 numbers predate()/differ from big.LITTLE parts.
3. Put all increments in one thread alternating between two packed
   counters. Fast again. Sharing, not atomicity, was the cost.
4. Deliberately break it: pack two counters into a
   `#[repr(C)] struct Pair { a: AtomicU64, b: AtomicU64 }` and have two
   threads hammer `a` and `b`. Then split the struct. (This is also why
   `crossbeam_utils::CachePadded` exists.)

## Pitfalls

- Padding wastes memory and can _hurt_ when counters are mostly read
  together (one line fetched once serves all readers). Pad the hot,
  write-mostly, independently-owned case.
- `align(64)` guarantees separation only if the _first_ field starts at
  a line boundary – `Vec` allocation alignment handles this here, but
  embedding a padded struct inside another struct needs care.
- The real fix is often Lab 01's: don't share at all – thread-local or
  returned partials. Padding is for when a shared array is the design.

## Quick quiz

1. Why does the packed version sometimes run _slower with more threads_
   even though each thread touches only its own counter?
2. Does padding change any result values? Why not?

<details><summary>Answers</summary>

1. Coherence traffic is per-line, not per-variable. Each write takes the
   line exclusive, evicting it from every other core; N writers on one
   line serialize on line transfers, whose cost grows with N.
2. No. Layout changes where bytes sit, not what operations mean –
   `fetch_add` on each counter is identical either way (Ch. 3's point:
   hardware habits affect performance, not the abstract algorithm).

</details>
