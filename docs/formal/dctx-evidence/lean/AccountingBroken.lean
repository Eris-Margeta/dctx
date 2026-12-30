/-
SPDX-License-Identifier: Apache-2.0
SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
MODELS: crates/dctx/src/evidence/domain/accounting.rs:UsageCounters.normalize at ad19ed81c0e7ea5f205c20f4690c51544c63c7c4
-/
/-! Negative control for Accounting.lean. Mutant accepts saturating subtraction
    even when the reported cache subsets exceed the input total.
    Expected result: cex:error on underflow_rejected_broken. -/
namespace EvidenceAccountingBroken

def splitInclusive (total read write : Nat) : Option Nat :=
  some (total - (read + write))

theorem underflow_rejected_broken : splitInclusive 79 70 10 = none := by
  decide

end EvidenceAccountingBroken
