# Lab 12 – Deductive Verification with Verus

**Book:** Ch. 12 (Formal Verification) – the SMT-deductive counterpart to Lab 11's Lean-kernel-checked safety proof.
**Tool:** [verus-lang/verus](https://github.com/verus-lang/verus) – a verifier for Rust whose specifications are written in Rust itself.

## Run

```sh
cargo test -p lab12-verus-verification   # the kernels, as ordinary Rust tests (any OS)
bash scripts/verus-verify.sh             # Verus proof check (downloads a pinned release)
```

The script was run on macOS arm64 with release `0.2026.12.20.7c69201`: all
kernels verified, zero errors. CI (`.github/workflows/verus.yml`) runs the
same script on `ubuntu-latest`.

## Why Verus, why here

Chapter 12 draws the line between _testing_ (some inputs) and _proof_
(all inputs). Lab 11 went one way with Anneal: capture the MIR, state
safety as a Lean theorem, kernel-check it – a small trusted core, but an
alpha tool limited to acyclic scalar code with a `True` property.

Verus takes a different point in the design space:

|              | Lab 11 (Anneal)         | Lab 12 (Verus)                                          |
| ------------ | ----------------------- | ------------------------------------------------------- |
| Specs        | separate Lean file      | in the Rust source (`requires`/`ensures`, `spec fn`)    |
| Proof engine | Lean kernel (small TCB) | SMT solver Z3 (bit-blasting, quantifiers by heuristics) |
| Scope here   | acyclic scalar safety   | loops, slices, recursive specs, functional correctness  |
| Failure mode | unsupported MIR         | proof obligation the solver cannot discharge            |

Neither is "better"; they are different trades. Verus proves stronger
claims (functional specs, invariants over loops), at the cost of a much
larger trusted computing base – the solver's answers are trusted, not
kernel-checked – and proofs that need human-written invariants and
lemmas. That trade is exactly the chapter's material.

## The kernels

| Kernel                | From   | What Verus proves                                               |
| --------------------- | ------ | --------------------------------------------------------------- |
| `debit_if_affordable` | Lab 04 | result equals the guarded spec; the subtraction cannot overflow |
| `shard_index_mask`    | Lab 10 | the mask equals `hash % SHARD_COUNT` (bit-vector proof)         |
| `count_in_shard`      | Lab 10 | the loop equals a recursive spec (loop invariant + lemma)       |

Three Verus ideas, one per kernel:

1. **Contracts and overflow.** `debit_if_affordable` has no `requires`
   clause, yet `balance - amount` is proved safe: the branch guards imply
   `0 <= amount <= balance`, so the result is in `[0, i64::MAX]`. Its
   `ensures` states the full functional behavior – Verus checks intent,
   not just absence of panics.
2. **Bit-vector reasoning.** `shard_index_mask` proves `hash & 15 ==
hash % 16` – a fact plain SMT arithmetic does not know. The
   `assert(...) by (bit_vector)` sends that one assertion to a
   bit-blasting solver. It does not know the exec assignment `r = hash &
15`, so the assertion restates it with `requires`.
3. **Loops.** `count_in_shard` is proved against a recursive `spec fn`.
   The loop invariant says the partial count matches the spec on the
   prefix `take(i)`; `count <= i` rules out overflow of `count + 1`; a
   two-line `proof fn` lemma connects `push` to the spec's `drop_last`
   recursion.

## What is being proved (and what is not)

The `ensures` clauses in [`verus/kernels.rs`](verus/kernels.rs) are the
complete claim – read them as the lab's contract:

- `debit_if_affordable`: for **all** `i64` inputs, the result is the
  guarded subtraction (or the untouched balance), never overflows, and is
  non-negative whenever the balance is.
- `shard_index_mask`: for **all** `u64` hashes, the masked index equals
  the remainder.
- `count_in_shard`: for **all** slices and shards below `SHARD_COUNT`,
  the loop result equals the recursive count.

What is _not_ proved:

- **Concurrency.** No atomics, threads or RCU here. Verus does support
  concurrent code (permission-based separation logic, `vstd` state
  machines), but that is a course of its own; Lab 09's model checker
  remains the tool in this repo for interleavings.
- **That the Cargo crate is the verified code.** `src/lib.rs` is a
  plain-Rust twin (the workspace must build with a stock toolchain), and
  `verus/kernels.rs` is the annotated copy. If they drift, the proofs
  stop describing the tested code. Real Verus projects avoid this by
  making one file both spec and implementation and building it with
  `vargo`/`cargo-verus`; this lab keeps Verus out of the Cargo build
  deliberately.
- **The verifier itself.** Verus's answer is only as trustworthy as Z3
  plus Verus's encoding into it (Lab 11's receipt-based TCB question is
  the contrast).

## Running it

`scripts/verus-verify.sh`:

- downloads the pinned binary release from GitHub into
  `~/.cache/perfbook-verus/<version>/` (prebuilt for Linux, macOS and
  Windows on the common architectures; `uname` selects the asset),
- on macOS clears the Gatekeeper quarantine on the downloaded binaries,
- reads the Rust toolchain the release expects from its `version.json`
  and installs it with `rustup` if needed (this pin wants Rust 1.100.1 –
  the same version the workspace pins, but Verus needs the full triple),
  and
- runs `verus --crate-type=lib verus/kernels.rs`.

Knobs: `VERUS_VERSION` (try another release), `VERUS_HOME` (reuse an
already-unzipped release), `VERUS_NO_INSTALL=1` (never run `rustup`),
`VERUS_CACHE` (download location).

Reading the verdict: each function reports `verified` or an error with a
source span; the final line counts them. Exit code 0 means every proof
obligation was discharged – it does not mean the specs say what you
meant. The specs are the ceiling.

## Experiments

1. **Negative polarity.** In `shard_index_mask`, delete the `requires r
== hash & 15` line. Verus now fails (`bit_vector` cannot know the exec
   assignment). Restore it, then change `% 16` to `% 15` – also fails.
   A proof you cannot break is a proof you should not trust.
2. **Specs are the ceiling.** Weaken `debit_if_affordable`'s `ensures` to
   just `r <= balance` and remove the inner `if balance >= amount`
   guard. Verus still reports an overflow – the _code_ is unsafe, no
   matter the spec. Now keep the guard but delete the functional
   `ensures`: the remaining `r <= balance` is proved even if the function
   returned `balance` always. Strong specs are what make proofs
   meaningful.
3. **Invariants are load-bearing.** In `count_in_shard`, delete `count
<= i as u64`: Verus then cannot prove `count + 1` cannot overflow.
   Delete the `lemma_count_push` call: the invariant fails at the end of
   the loop body. Each line of a proof has a job – remove it and read the
   error.
4. **Strengthen the loop spec.** Add `ensures count <= hashes@.len()` to
   `count_in_shard`. It follows from the invariant at exit; it is a good
   exercise in seeing what the invariant already gives you.
5. **Cross-check with Lab 11.** Run `bash scripts/anneal-verify.sh` (Linux
   only) and compare the claims: Anneal proves _safety_ of four scalar
   kernels; Verus proves _functional correctness_ of two of them plus a
   loop. Same book chapter, different machines.

## Pitfalls

- **Verus is not Cargo.** The `verus` binary comes from the release zip,
  and it drives its own rustc through rustup. Keep the release and its
  toolchain a matched set; the script reads the triple from
  `version.json` rather than assuming yours.
- **Spec arithmetic is mathematical.** In spec code `balance - amount`
  is an `int` (hence `as i64` in `debit_spec`), while exec code is
  fixed-width and overflow-checked. Most Verus friction lives at that
  boundary.
- **`by (bit_vector)` sees only the assertion.** It has no idea what the
  surrounding exec code computed; pass facts in with `requires`.
- **SMT proofs are brittle.** An `assert` or lemma is part of the proof,
  not a comment. A different solver version can in principle change a
  verdict; the bundled Z3 is pinned with the release for this reason.
- **Two copies drift.** The tested Rust and the verified Rust are
  separate files here; change both or the lab lies to you.

## Quick quiz

1. `debit_if_affordable` has no `requires` clause, yet its subtraction is
   proved safe. Where does the necessary precondition come from?
2. Why does `assert(r == hash % 16) by (bit_vector)` need
   `requires r == hash & 15`, when `r` was literally just assigned that?
3. In `count_in_shard`, which invariant fact rules out overflow of
   `count + 1`, and why is it true?
4. If a Verus proof passes, what have you actually proved – and what are
   you trusting?

<details><summary>Answers</summary>

1. From the branch guards: inside `if balance >= amount` (itself inside
   `if amount >= 0`), the subtraction satisfies `0 <= amount <=
balance`, so the result fits in `i64`. Verus propagates those facts
   through the control flow.
2. Because `by (bit_vector)` is a separate bit-blasting query over the
   assertion only – it does not see the exec code that computed `r`. The
   `requires` restates the one linking fact; the solver then proves the
   assertion for every `hash` and every `r` satisfying it.
3. `count <= i as u64`, together with `i < hashes.len()` in the loop and
   `usize::MAX == u64::MAX` on 64-bit: `count + 1 <= i + 1 <= len <=
u64::MAX`. The invariant is maintained because `count` grows only when
   `i` grows.
4. You proved that for all inputs satisfying the `requires` clauses, the
   exec code satisfies the `ensures` clauses – no panics on the checked
   paths, and whatever the specs state. You are trusting that the specs
   say what you meant, that Verus's encoding and the bundled Z3 are
   correct, and that the verified file is the code you run (here: that it
   matches `src/lib.rs`).

</details>
