# Lab 08 — A Lock-Free Stack, the ABA Problem, and Deferred Reclamation

**Book:** Ch. 10 (Data Structures), §14.2 (lockfree), Ch. 9 (deferred processing) applied.

## Run

```sh
cargo run -p lab08-lockfree-stack --release
cargo test -p lab08-lockfree-stack
```

## What's here

`Stack` is the Treiber stack (1992): push and pop are CAS loops on one
atomic head pointer — no locks, so a stalled thread never blocks others
(the book's definition of lock-freedom progress, §14.2).

```text
push:  new.next = head;  while !CAS(head, new) { reload }
pop:   next = head.next; while !CAS(head, next) { reload }; return head.value
```

The interesting part is what happens to the popped node. Freeing it
immediately (the C textbook version) is a use-after-free waiting to
happen: another thread may have loaded `head`, be about to read
`head.next`, and the memory gets recycled underneath it. Worse, the
recycled address may reappear as a *new* head — the **ABA problem**:
a stale CAS compares equal (A…B…A) and links the stack to garbage.

This lab's fix is deferred reclamation, straight from Ch. 9: popped
nodes go to a `retired` list and are freed only in `Drop`, when scoped
threads have joined and nobody can reference the stack. While the stack
lives, addresses are never reused, dereferences in the CAS loop are
always valid, and ABA is impossible. The cost is memory: retired nodes
accumulate until the stack dies (epochs/`crossbeam-epoch` bound that
in production).

All unsafe code is in `push`/`pop`/`Drop`, each block carrying its
safety argument inline. Everything else — the CAS loops, the tests —
is safe Rust driving an unsafe container, the standard library's own
pattern.

## Experiments

1. **Break it (in a scratch copy):** free the node in `pop` with
   `Box::from_raw`. Run the concurrent test under stress (raise counts,
   `--release`). It will eventually crash or corrupt — undefined
   behavior that usually "works". This is why the book insists on
   validation under sanitizers/TSAN (§11) for lock-free code.
2. Bound the retired list: free retired nodes older than N epochs
   (Lab 05's `GraceQueue` shape). Measure memory vs. safety margin.
3. The ABA-safe production approach uses hazard pointers or epoch
   reclamation (`crossbeam-epoch`) instead of leak-until-drop. Sketch
   how a hazard pointer would change `pop`'s first three lines.
4. Contrast with a blocking queue: rewrite the API as
   `Mutex<VecDeque<T>>` + `Condvar` (Ch. 10's lock-based slot).
   Throughput lower, reasoning trivial. When is that the right trade?

## Pitfalls

- `compare_exchange_weak` may fail spuriously — always loop. On ARM
  this is common; on x86 rare. Never assert single-shot CAS success.
- Lock-freedom ≠ wait-freedom: an unlucky thread can retry forever
  while others progress. The system progresses; the thread may not.
- `unsafe impl Sync for Stack` is a *promise*. Its justification is
  the contract in the file header. Change reclamation and you must
  re-argue it.

## Quick quiz

1. Why can a thread safely read `(*head).next` even if `head` was
   already popped by another thread?
2. How does retiring (not freeing) popped nodes prevent ABA?

<details><summary>Answers</summary>

1. The popped node's allocation is still alive — it sits in the
   retired list until `Drop`. The read sees a stable, never-rewritten
   `next`; if the pop already happened, our CAS will fail (head has
   moved) and we retry.
2. ABA needs an address to be freed and reused as a different node
   with the same bit pattern. Never freeing during the stack's life
   means addresses are unique per node, so a stale expected value can
   never accidentally match again.

</details>
