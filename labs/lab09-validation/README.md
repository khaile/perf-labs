# Lab 09 — Validation: Stress, Invariants, Replay, and Exhaustive Interleavings

**Book:** Ch. 11 (Validation), Ch. 12 (Formal Verification) — the bridge between them.

## Run

```sh
cargo run -p lab09-validation --release
cargo test -p lab09-validation
```

## What's here

### A. Stress with an invariant and a replay oracle

`run_workload` runs concurrent bank transfers while three checks fire:

1. **Invariant (§11.3):** a reader thread repeatedly locks *all*
   accounts in index order and asserts the total is unchanged. Locking
   accounts one at a time would catch mid-transfer states and report
   false violations — the snapshot must be atomic, so all locks are
   held simultaneously (hierarchical locking, Lab 04).
2. **Replay oracle (§11.4):** each thread's operations come from a
   seeded xorshift RNG and are recorded. After joining, the recorded
   stream is replayed sequentially; final balances must match exactly.
   Transfers on sufficient funds commute, so any interleaving equals
   the replay — a mismatch means a lost/duplicated transfer, a torn
   balance, or a lock-order bug, and the seed reproduces it every time.
3. **Bounded failure:** opening balances are sized so no transfer can
   ever fail in any interleaving (worst-case outflow per account ≪
   opening). That makes "commutes" airtight instead of hopeful.

The lesson generalizes: a stress test without a *checkable oracle*
(invariant, model, replay) only proves the program didn't crash.

### B. Exhaustive interleaving search (Ch. 12 in miniature)

`reachable_finals_load_store` BFS-explores every interleaving of two
threads doing load/add/store increments and collects the exact set of
reachable final values: for 2×2 it is `{2, 3, 4}` — proof, not
sampling, that lost updates happen. The atomic model
(`fetch_add` as one step) reaches only `{4}`.

State space grows combinatorially, which is why real model checkers
(Loom, herd7, CBMC — §12.3) exist: they explore the *same* idea over
real code with pruning and partial-order reduction. The hand-rolled
version here is honest about its limits: tiny programs only.

## Experiments

1. Shrink opening balances until transfers can fail. Replay no longer
   matches under some interleavings — the oracle assumption broke.
   How would you record *outcomes* too and restore determinism?
2. Add a third thread to the load/store explorer (state grows; watch
   the visited-set explode). This is the curse §12.1 warns about.
3. Replace the hand explorer with `loom`: rewrite `count_with_atomic`
   Lab 01-style behind `#[cfg(loom)]` and run `cargo loom check`.
   Compare reachable outcomes with the BFS sets. For machine-checked
   proofs over real MIR instead of models, see Lab 11 (Anneal).
4. Make the reader in A lock accounts in *reverse* order once. It
   introduces a lock-order cycle vs. workers → hang. The invariant
   checker must obey the same protocol as the code it checks.

## Pitfalls

- A stress test that "ran 10 minutes without failing" is evidence, not
  proof. §11 pairs it with oracles (here) and Ch. 12 proves models.
- Non-deterministic seeds destroy reproducibility: always log the seed,
  thread count, and op stream on failure.
- Invariant readers that don't snapshot atomically manufacture bugs
  that aren't there (and hide the ones that are).

## Quick quiz

1. Why must every transfer succeed in every interleaving for replay to
   be a valid oracle?
2. What does BFS give you that 10,000 stress runs do not?

<details><summary>Answers</summary>

1. Replay reorders operations. If a transfer's success depends on the
   current balance, reordering can flip outcomes (success ↔ failure),
   so concurrent and replayed results legitimately differ — the
   comparison would flag correct code. Sufficient funds removes the
   order dependence.
2. Completeness for the model: BFS visits *every* reachable state, so
   "final ∈ {2,3,4}" is a theorem about the model. Stress runs sample
   schedules; a rare bad interleaving can hide for billions of runs
   (§12.2's motivation for formal methods).

</details>
