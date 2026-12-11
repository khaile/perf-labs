-- Lab 11 proof: every captured kernel body is `BodyVerified`
-- (fault-free execution on all well-typed inputs; see Spec.lean for
-- the exact, deliberately safety-only claim).
--
-- The proofs use Anneal's bundled abstract-interpretation prover
-- (`Anneal.AiPcc.MirPcc`): `AutoProve.bodyVerified_of_autoVerifyAcyclic`
-- discharges each acyclic scalar body with `rfl` certificates and no
-- manual weakest-precondition stepping. This is the same pattern as
-- upstream's `tests/cargo-anneal/tests/aipcc_e2e` regression tests.
-- If a kernel stops being acyclic/scalar, this proof stops applying
-- -- by design: see the proof-scaling skill, do not weaken Spec.lean.

module
prelude
public import Expected
import Anneal.AiPcc.MirPcc

namespace Proof

open Trusted.MirSemantics Anneal.MirWp Anneal.AiPcc

private theorem body0_verified :
    BodyVerified Captured.program 0 Captured.body_0
      (Spec.specs.safety Captured.body_0.identity) :=
  AutoProve.bodyVerified_of_autoVerifyAcyclic rfl rfl rfl

private theorem body1_verified :
    BodyVerified Captured.program 1 Captured.body_1
      (Spec.specs.safety Captured.body_1.identity) :=
  AutoProve.bodyVerified_of_autoVerifyAcyclic rfl rfl rfl

private theorem body2_verified :
    BodyVerified Captured.program 2 Captured.body_2
      (Spec.specs.safety Captured.body_2.identity) :=
  AutoProve.bodyVerified_of_autoVerifyAcyclic rfl rfl rfl

private theorem body3_verified :
    BodyVerified Captured.program 3 Captured.body_3
      (Spec.specs.safety Captured.body_3.identity) :=
  AutoProve.bodyVerified_of_autoVerifyAcyclic rfl rfl rfl

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, True.intro⟩
  have hAll : BodiesVerified Captured.program Spec.specs 0 Captured.program.bodies :=
    ⟨body0_verified, body1_verified, body2_verified, body3_verified, True.intro⟩
  intro defId body found
  have hSub := bodiesVerified_getElem hAll defId body found
  rw [Nat.zero_add] at hSub
  exact hSub

end Proof
