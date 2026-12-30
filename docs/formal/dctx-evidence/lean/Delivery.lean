/-
SPDX-License-Identifier: Apache-2.0
SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
MODELS: crates/dctx/src/evidence/domain/delivery.rs:ReceiverLedger.can_reference at 8f4852a58e0fe1a0c1ca67374252a30ff03548e7
-/
/-! Reference admission from crates/dctx/src/evidence/domain/delivery.rs:
    ReceiverLedger.can_reference, ReceiverLedger.reset.
    Host verification is represented by explicit evidence inputs. -/
namespace EvidenceDelivery

structure Grant where
  receiver : Nat
  scope : Nat
  incarnation : Nat
  epoch : Nat
deriving DecidableEq

inductive Mode where
  | reconstructible
  | activeContext
deriving DecidableEq

structure Check where
  offered : Grant
  current : Grant
  acknowledged : Bool
  authorized : Bool
  evidenceCurrent : Bool
  mode : Mode
  proofMode : Option Mode
  now : Nat
  useUntil : Nat
  expiresAt : Nat

def admits (c : Check) : Bool :=
  decide (c.offered = c.current ∧
          c.acknowledged = true ∧
          c.authorized = true ∧
          c.evidenceCurrent = true ∧
          c.proofMode = some c.mode ∧
          c.now < c.useUntil ∧
          c.useUntil ≤ c.expiresAt ∧
          c.expiresAt ≤ c.now + 300000)

def reset (g : Grant) : Grant := { g with epoch := g.epoch + 1 }

/-- The actual admission decision supplies an exact grant and matching verified mode. -/
theorem admits_matching_proof (c : Check) (h : admits c = true) :
    c.offered = c.current ∧ c.acknowledged = true ∧
      c.authorized = true ∧ c.evidenceCurrent = true ∧ c.proofMode = some c.mode := by
  have valid := of_decide_eq_true h
  exact ⟨valid.1, valid.2.1, valid.2.2.1, valid.2.2.2.1, valid.2.2.2.2.1⟩

theorem acknowledgement_alone_denied (c : Check) (missing : c.proofMode = none) :
    admits c = false := by
  apply decide_eq_false
  intro valid
  have impossible := missing.symm.trans valid.2.2.2.2.1
  cases impossible

theorem reset_denies_old_grant (c : Check) (resetApplied : c.current = reset c.offered) :
    admits c = false := by
  apply decide_eq_false
  intro valid
  have impossible := congrArg Grant.epoch (valid.1.trans resetApplied)
  exact Nat.ne_of_lt (Nat.lt_succ_self c.offered.epoch) impossible

theorem revocation_denies_reference (c : Check) (revoked : c.authorized = false) :
    admits c = false := by
  apply decide_eq_false
  intro valid
  have impossible := revoked.symm.trans valid.2.2.1
  cases impossible

theorem expired_lease_denies_reference (c : Check) (expired : c.expiresAt ≤ c.now) :
    admits c = false := by
  apply decide_eq_false
  intro valid
  have afterNow := valid.2.2.2.2.2.1
  have covered := valid.2.2.2.2.2.2.1
  exact Nat.not_lt_of_ge expired (Nat.lt_of_lt_of_le afterNow covered)

theorem short_lease_denies_reference (c : Check) (short : c.expiresAt < c.useUntil) :
    admits c = false := by
  apply decide_eq_false
  intro valid
  exact Nat.not_le_of_lt short valid.2.2.2.2.2.2.1

/-- An eligible reference exists with complete transport and host evidence. -/
theorem eligible_reference :
    admits ⟨⟨1, 2, 3, 0⟩, ⟨1, 2, 3, 0⟩, true, true, true,
      .reconstructible, some .reconstructible, 3, 4, 5⟩ = true := by
  decide

end EvidenceDelivery

/-- info: 'EvidenceDelivery.admits_matching_proof' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceDelivery.admits_matching_proof
/-- info: 'EvidenceDelivery.acknowledgement_alone_denied' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceDelivery.acknowledgement_alone_denied
/-- info: 'EvidenceDelivery.reset_denies_old_grant' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceDelivery.reset_denies_old_grant
/-- info: 'EvidenceDelivery.revocation_denies_reference' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceDelivery.revocation_denies_reference
/-- info: 'EvidenceDelivery.expired_lease_denies_reference' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceDelivery.expired_lease_denies_reference
/-- info: 'EvidenceDelivery.short_lease_denies_reference' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceDelivery.short_lease_denies_reference
/-- info: 'EvidenceDelivery.eligible_reference' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceDelivery.eligible_reference
