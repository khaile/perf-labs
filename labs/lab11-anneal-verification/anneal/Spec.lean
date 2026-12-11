-- Lab 11 specification for the perfbook scalar kernels.
--
-- Provenance (spec-authoring Step 1: intent from non-body channels):
-- the contracts below synthesize the doc comments and unit tests of
-- labs 01/04/09/10 (src/lib.rs contracts: totality on all inputs,
-- power-of-two shard mask, constant shift amounts, guarded
-- subtraction) with the Rust signatures. Clause tally:
-- clauses: 4, client-exercised: 4 (one per kernel, each covered by
-- the Rust tests in src/lib.rs; see README "What is being proved").
--
-- Scope decision (initial, safety-only): `property` is `True`, so this
-- specification asserts capture-level safety only -- every captured
-- body executes without fault (undefined behavior, panicking assert,
-- division/remainder by zero, overflowing arithmetic under the
-- captured overflow-checks configuration) on every well-typed input.
-- It deliberately does NOT assert functional equivalence (e.g.
-- `shard_index h < 16`); strengthening `property` is the lab's
-- follow-up exercise. `safety` is `True` because all four kernels are
-- safe `fn`s: Profile v1 assumes caller preconditions only for
-- `unsafe` functions, so totality must come from the bodies.
--
-- Do not import Anneal.* proof libraries here: specification modules
-- are the human-review surface (spec-authoring Step 5).

module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirSemantics

def specs : Specs :=
  { safety := fun _ _ => True
    property := fun _ => True }

end Spec

end
