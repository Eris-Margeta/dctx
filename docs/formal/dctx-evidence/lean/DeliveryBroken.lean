/-
SPDX-License-Identifier: Apache-2.0
SPDX-FileCopyrightText: 2026 Eris Margeta
MODELS: crates/dctx/src/evidence/domain/delivery.rs:ReceiverLedger.can_reference at ad19ed81c0e7ea5f205c20f4690c51544c63c7c4
-/
/-! Negative control for Delivery.lean. Mutant treats an ACK as residency proof.
    Expected result: cex:error on acknowledgement_alone_denied_broken. -/
namespace EvidenceDeliveryBroken

def admits (acknowledged authorized evidenceCurrent proof : Bool) : Bool :=
  acknowledged && authorized && evidenceCurrent && (proof || acknowledged)

theorem acknowledgement_alone_denied_broken :
    admits true true true false = false := by
  decide

end EvidenceDeliveryBroken
