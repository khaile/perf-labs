# Lab 11 – Formal Verification with Google Anneal

**Book:** Ch. 12 (Formal Verification), Ch. 11 (Validation) – the "proof" end of Lab 09's spectrum.
**Tool:** [google/anneal](https://github.com/google/anneal) – a formal verifier for Rust in Lean 4 (alpha).

## Run

```sh
cargo test -p lab11-anneal-verification     # the kernels, as ordinary Rust tests (any OS)
bash scripts/anneal-verify.sh               # Anneal proof check (Linux only, see below)
```

**Status:** verified end-to-end on 2026-12-11 in a Linux container
(podman, arm64 host, x86_64 capture target): receipt
`tainted_crate_verified`, scope `crate`, all four bodies selected –
the sole taint is `--allow-unsandboxed-elaboration` (no bubblewrap in
the container; the proof itself is Lean-kernel-checked either way, and
the receipt discloses the taint). Upstream's own scalar and signed
AiPcc fixtures verified in the same environment as controls. The CI
workflow runs the same script on `ubuntu-latest` _without_ the
unsandboxed flag, where a pass is untainted `[OK]`.

## Why Anneal, why here

Chapter 12 argues that testing samples behavior while proof covers it –
all inputs, all paths. Lab 09 did the honest miniature version
(hand-rolled BFS over interleavings of a _model_). Anneal takes the
next step: it captures the MIR of the real Rust code, states the claim
as a Lean 4 theorem over a mechanized MIR semantics, and kernel-checks
the proof. The receipt records exactly what was proven, what was
assumed, and under what configuration – the artifact-shaped answer to
Ch. 12's "who checks the checker?" (a small TCB around Lean's kernel).

Anneal needs three ingredients, and this lab provides all three:

| Ingredient    | Here                                                            |
| ------------- | --------------------------------------------------------------- |
| program       | `src/lib.rs` – four scalar kernels lifted from Labs 01/04/09/10 |
| specification | `anneal/Spec.lean`                                              |
| proof         | `anneal/Proof.lean`                                             |

## The kernels

Pure, total, acyclic scalar functions – deliberately inside Anneal's
current Profile v1 (pointer-free scalar) subset:

| Kernel                | From            | Fault being excluded                             |
| --------------------- | --------------- | ------------------------------------------------ |
| `xorshift64star_step` | Lab 09 RNG      | shift-by-≥64, multiply overflow panic            |
| `fnv1a_step`          | Lab 10 hash     | multiply overflow panic                          |
| `shard_index`         | Lab 10 routing  | remainder-by-zero (divisor is a `const 16`)      |
| `debit_if_affordable` | Lab 04 transfer | signed overflow (guard = the exact precondition) |

Note what is _not_ here: no pointers, atomics, threads, allocation, or
loops. The Lab 07 memory-ordering code, Lab 08 lock-free stack, and
Lab 06 RCU are outside the alpha verifier's reach – Ch. 12's honest
boundary today. Lab 09's model checker remains the tool for those.

## What is being proved (and what is not)

`anneal/Spec.lean` sets `safety := True` (the kernels are safe `fn`s;
Profile v1 only consumes caller preconditions for `unsafe` fns, so
totality must come from the bodies) and `property := True`. The claim
is therefore precisely **`BodyVerified` for every captured body**:
on every well-typed input, execution faults never – no UB, no failed
assert (panic), no division/remainder by zero, no overflowing
arithmetic under the captured configuration. Note the receipt's
`configuration.overflow_checks: false` for request-mode capture:
plain arithmetic is wrapping in the captured MIR, which is why the
kernels prefer overflow-independent formulations (u128 widening,
mask routing, guarded subtraction) whose safety does not hinge on
that flag. Proofs are one-liners per body via
Anneal's bundled abstract interpreter
(`AutoProve.bodyVerified_of_autoVerifyAcyclic rfl rfl rfl`), the same
pattern as upstream's `aipcc_e2e` regression tests.

This is a _safety_ proof, not a functional one: the spec does not
assert `shard_index h < 16` or that the debit guard computes the
intended balance. Spec-authoring discipline matters here – a `True`
property is a deliberate, documented scope decision (see the header
of `Spec.lean` and its clause tally), not an oversight. Strengthening
the property is Exercise 3 below.

Anneal is **alpha** (`0.2.0-alpha` era; this lab pins
`48eb5a8d1339f1aa21564011583327b66639f601`, 2026-12-11). Passing
receipts are "useful oracle for bugginess" evidence per upstream –
not a production soundness guarantee. Exit codes: `0` verified,
`1` verification failed, `2` operational error, `3` fast-check only.

## Running it (Linux required for capture)

Typed MIR capture authenticates the loaded rustc driver **on Linux
only** – on macOS capture fails closed with exactly that message
(verified while writing this lab; the receipt's human card points at
`cargo anneal skill`). So:

- **Linux / CI / Linux container:** `bash scripts/anneal-verify.sh`
  builds `cargo-anneal` + capture from the pinned Anneal rev with
  nightly-2026-05-31, installs Lean v4.35.0, and runs
  `verify --request anneal/request.json`. In a container without
  bubblewrap, set `ANNEAL_ALLOW_UNSANDBOXED=1` – the receipt is then
  marked **TAINTED** (elaboration ran unsandboxed), which the receipt
  discloses rather than hides.
- **CI:** `.github/workflows/anneal.yml` (manual, or on Lab 11
  changes) runs the same script on `ubuntu-latest` and uploads the
  receipt artifact.
- **Upstream setup path (Linux):** `nix build .#omnibus-archive`,
  `cargo run -p cargo-anneal -- setup --local-archive …`, then
  `cargo anneal verify --request …`. (The Nix omnibus currently fails
  to _build_ on macOS – capture links `-lz`, unresolved in the Darwin
  sandbox – another reason the components path above is the script's
  default.)

Reading the verdict: whole-crate runs print `[OK]` only when
untainted and warning-free; selected-unit runs print `[SCOPED]`;
anything with `--allow-*` flags is `[TAINTED]` by construction.
Trust the receipt JSON + exit code, not just the card.

## Experiments

1. **Negative polarity (the spec must be able to fail):** change
   `shard_index` to take the divisor as a parameter
   (`hash % n`). Re-run the script: capture/verification must now
   fail – `n = 0` is a reachable fault, and no guards exist. Restore
   the constant. If your change still passes, you misread the verdict.
2. **Break the guard – and watch the configuration:** make
   `debit_if_affordable` subtract unconditionally. Under the default
   capture (`overflow_checks: false` in the receipt) the subtraction
   wraps in the MIR model, so the safety proof may still pass –
   the guard's value only bites with overflow checks on. Re-capture
   via the `--manifest-path` shortcut with `--overflow-checks` and
   confirm the unguarded version now fails while the guarded one
   (branch ⇒ `0 <= amount <= balance`) passes. The receipt records
   which configuration each verdict belongs to; never quote one
   without the other.
3. **Strengthen the spec:** replace `property := True` for one kernel
   with its functional claim (start with `shard_index`: every return
   is `< 16`). Follow `cargo anneal skill spec-authoring` (intent from
   tests/docs first; no echo specs) and `skill proof-scaling`
   (Model + DomainProof). This is a real undertaking – budget an
   afternoon, and keep this lab's safety proof green as the fallback.
4. Try `--select shard_index` (selected-unit scope) via the
   `--manifest-path` shortcut and compare the `[SCOPED]` receipt
   against the whole-crate `[OK]`.
5. Run the upstream standalone example (`cargo anneal skill
--example`) once, then mutate `zero()` to return `1` and watch it
   fail – the smallest possible feel for proof-vs-code checking.

## Pitfalls

- **Platform:** capture is Linux-only in the alpha; a macOS "pass"
  does not exist. Use CI or a container, and read the receipt's
  taint flags.
- **Version pinning is load-bearing:** nightly-2026-05-31, Lean
  v4.35.0, and the Anneal rev are a matched set. "Latest everything"
  fails closed (by design – capture checks the rustc commit).
- **`True` specs prove safety, not intent.** The lab is honest about
  which claim is machine-checked; keep it that way when you extend.
- **Profile boundary:** adding a loop, slice, or pointer to a kernel
  moves it out of the acyclic scalar prover's reach (Profile v2 is
  experimental and has no aliasing model). Expect `unsupported`
  diagnostics, and treat them as information, not bugs to hack around.

## Quick quiz

1. Why must `shard_index`'s divisor be a constant for the safety
   proof to go through on a _safe_ function?
2. Your receipt says `[OK]` but a teammate says the elaboration ran
   with `--allow-unsandboxed-elaboration`. Contradiction?

<details><summary>Answers</summary>

1. For safe functions, `BodyVerified` quantifies over _all_ well-typed
   arguments – there is no caller-precondition channel. A parameter
   divisor admits `0`, and remainder-by-zero faults. A `const 16`
   makes the fault unreachable for every input, which is exactly
   what the abstract interpreter proves.
2. Yes – unsandboxed elaboration taints the run, and the card would
   read `[TAINTED]`, not `[OK]` (TAINTED outranks OK in the verdict
   tiers). Either the run wasn't unsandboxed, or someone is reading
   the wrong receipt. Check `assumptions`/`elaboration_sandbox` in
   the JSON.

</details>
