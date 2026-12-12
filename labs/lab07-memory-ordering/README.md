# Lab 07 – Memory Ordering: Message Passing, Store Buffering, Seqlock

**Book:** Ch. 15 (Memory Ordering), Appendix C (Why Memory Barriers?), §14.3/§13.5 (seqlocks). Read Ch. 15 with this lab open.

## Run

```sh
cargo run -p lab07-memory-ordering --release
cargo test -p lab07-memory-ordering
```

## What's here

### A. Message passing – one flag publishes another variable

`message_passing_ordered`: writer stores data (Relaxed), then stores
`ready=true` with **Release**; reader spins on **Acquire** load of
`ready`, then reads data. The Acquire/Release pair forms a
*synchronizes-with* edge: everything the writer did before the Release
store is visible to the reader after the Acquire load. This is the
single most reused pattern in the book (§15.3.3, Fig. 15.3).

`message_passing_relaxed_once` removes both orderings. The language
model now permits seeing `ready` before data. On x86 the hardware is
TSO (stores are never reordered with other stores by the CPU), so you
will likely measure 0/200 anomalies – and that is exactly the trap the
book warns about since Ch. 3: *it worked in testing* ≠ *it is correct*.
On ARM (Apple silicon!), stores *can* be reordered by hardware.

`message_passing_fenced` shows the explicit-fence spelling
(`fence(Release)` / `fence(Acquire)`) – equivalent ordering glue,
sometimes clearer at the "barrier" abstraction level of Appendix C.

### B. Store buffering – the forbidden outcome

Both threads store 1, then load the other's variable. Can both loads
see 0? With Relaxed on x86: yes (each load can hit before the other's
store drains from its store buffer) – count them. With SeqCst: never;
SeqCst imposes a single total order consistent with program order, and
(0,0) would contradict it. The test asserts only the SeqCst half,
because asserting "Relaxed *must* reorder" would be hardware-flaky.

### C. Seqlock – optimistic reads, retry on tear

`SeqLock` holds an even/odd sequence counter over an *(x, y)* pair
that must always satisfy x == y. Writers (serialized by a mutex) flip
the sequence odd, write both fields, flip even with Release. Readers
load Acquire, copy both fields, re-load Acquire, and accept only if
the sequence is unchanged – otherwise a write overlapped and the pair
may be torn, so retry without ever blocking the writer.

Kernel seqlocks protect plain memory and can produce torn reads that
readers must sanitize (§14.3). Rust forbids unsynchronized plain-memory
reads, so our payload fields are individually atomic: tearing is
*logically* possible mid-retry, never undefined behavior. A real Rust
seqlock over non-atomic data needs `UnsafeCell` plus a proof that
torn reads are harmless – a good advanced exercise, not a first step.

## Experiments

1. Run A' under `cargo test` many times on ARM vs x86 (if you have
   both). Note how "0 anomalies" survives relaxed code on TSO machines
   while the *model* still forbids relying on it.
2. In B, replace Relaxed stores with `Release` stores and loads with
   `Acquire` separately. Does (0,0) still happen? Map the outcome to
   the book's barrier-pairing table (Table 15.2-ish): which pairs
   forbid SB, which only forbid MP/...
3. Break C deliberately: remove the second sequence check. The
   `x == y` assertion will eventually fire under the concurrent test.
   Restore it. That failure *is* the seqlock lesson.
4. Extend C to a *64-bit-aligned pair publication* problem: publish a
   `(u64, u64)` movement vector (`pos_x, pos_y`) that must be read
   atomically-consistent, without a lock in the read path.

## Pitfalls

- Ordering is about *pairs of operations across variables*, not about
  "making this load fresh". `Acquire` on an unrelated variable does
  nothing for your data.
- `SeqCst` is a correctness hammer with a real cost on ARM. Default to
  Acquire/Release; reach for SeqCst when you need a total order
  (Lab 09's explorer is about reasoning this through).
- Spin loops without `spin_loop()` / `yield` starve SMT siblings and
  burn power; the book's `cpu_relax()` (§3.1.8-ish) is the ancestor
  of `std::hint::spin_loop`.

## Quick quiz

1. Reader sees `ready == true` (Acquire). Why must it now see `data`
   from *before* the writer's Release store?
2. Why do we never assert that the Relaxed SB test *finds* (0,0)?

<details><summary>Answers</summary>

1. Release/Acquire create a synchronizes-with happens-before edge:
   reads after an Acquire load that observes the Release store are
   ordered after everything sequenced-before that store, including
   the data store. No compiler or hardware reordering can move the
   data read above the flag read across that edge.
2. (0,0) is *permitted* by the model but not *required* by hardware.
   A fast machine, a quiet scheduler, or TSO timings may simply never
   produce it in N tries. Correctness arguments must rest on the
   memory model (Ch. 15), not on observed anomalies.

</details>
