/-
SPDX-License-Identifier: Apache-2.0
SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
MODELS: crates/dctx/src/evidence/domain/delivery.rs:ReceiverLedger.can_reference at 8f4852a58e0fe1a0c1ca67374252a30ff03548e7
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
