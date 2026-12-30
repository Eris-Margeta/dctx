/-
SPDX-License-Identifier: Apache-2.0
SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
MODELS: crates/dctx/src/evidence/domain/accounting.rs:UsageCounters.normalize at 8f4852a58e0fe1a0c1ca67374252a30ff03548e7
-/
/-! Pricing rules from crates/dctx/src/evidence/domain/accounting.rs:
    UsageCounters.normalize and ReceiptLedger.record.
    Natural numbers model exact count arithmetic before machine bounds,
    and receipt entries stand for raw values before conversion to charges. -/
namespace EvidenceAccounting

def splitInclusive (total read write : Nat) : Option Nat :=
  if read + write ≤ total then some (total - (read + write)) else none

private theorem bounded_sub_add (total subset : Nat) (fits : subset ≤ total) :
    total - subset + subset = total := by
  induction subset generalizing total with
  | zero => rfl
  | succ subset ih =>
    cases total with
    | zero => exact False.elim (Nat.not_succ_le_zero subset fits)
    | succ total =>
      rw [Nat.succ_sub_succ_eq_sub, Nat.add_succ, ih total (Nat.le_of_succ_le_succ fits)]

theorem inclusive_counts_conserved (total read write uncached : Nat)
    (accepted : splitInclusive total read write = some uncached) :
    uncached + (read + write) = total := by
  unfold splitInclusive at accepted
  cases Nat.decLe (read + write) total with
  | isTrue fits =>
    rw [if_pos fits] at accepted
    have exactCount := Option.some.inj accepted
    rw [← exactCount]
    exact bounded_sub_add total (read + write) fits
  | isFalse impossible =>
    rw [if_neg impossible] at accepted
    cases accepted

theorem inclusive_underflow_rejected (total read write : Nat)
    (impossible : total < read + write) : splitInclusive total read write = none := by
  unfold splitInclusive
  rw [if_neg (Nat.not_le_of_lt impossible)]

inductive Input where
  | inclusive (count : Nat)
  | disjoint (count : Nat)
  | unknown

structure Counters where
  input : Input
  read : Option Nat
  write : Option Nat
  output : Option Nat

abbrev Quantities := Nat × Nat × Nat × Nat

def combine (c : Counters) (uncached : Nat) : Option Quantities :=
  match c.read, c.write, c.output with
  | some read, some write, some output => some (uncached, read, write, output)
  | _, _, _ => none

def normalize (c : Counters) : Except Unit (Option Quantities) :=
  match c.input with
  | .unknown => .ok none
  | .disjoint uncached => .ok (combine c uncached)
  | .inclusive total =>
    match splitInclusive total (c.read.getD 0) (c.write.getD 0) with
    | none => .error ()
    | some uncached => .ok (combine c uncached)

theorem unknown_input_stays_unknown (read write output : Option Nat) :
    normalize ⟨.unknown, read, write, output⟩ = .ok none := rfl

theorem missing_output_is_not_zero (total read write : Nat)
    (fits : read + write ≤ total) :
    normalize ⟨.inclusive total, some read, some write, none⟩ = .ok none := by
  change (match splitInclusive total read write with
    | none => Except.error ()
    | some _ => Except.ok none) = (Except.ok none : Except Unit (Option Quantities))
  rw [splitInclusive, if_pos fits]

inductive Status where
  | recorded
  | duplicate
  | conflict

abbrev Ledger := List (Nat × Nat)

def lookup (id : Nat) : Ledger → Option Nat
  | [] => none
  | (key, value) :: tail => if key = id then some value else lookup id tail

def record (id value : Nat) (ledger : Ledger) : Status × Ledger :=
  match lookup id ledger with
  | none => (.recorded, (id, value) :: ledger)
  | some previous =>
    if previous = value then (.duplicate, ledger) else (.conflict, ledger)

theorem exact_replay_is_duplicate (id value : Nat) (ledger : Ledger)
    (seen : lookup id ledger = some value) :
    record id value ledger = (.duplicate, ledger) := by
  unfold record
  rw [seen]
  change (if value = value then (Status.duplicate, ledger) else (Status.conflict, ledger))
    = (Status.duplicate, ledger)
  rw [if_pos rfl]

theorem conflicting_replay_cannot_change_ledger (id previous next : Nat) (ledger : Ledger)
    (seen : lookup id ledger = some previous) (changed : previous ≠ next) :
    record id next ledger = (.conflict, ledger) := by
  unfold record
  rw [seen]
  change (if previous = next then (Status.duplicate, ledger) else (Status.conflict, ledger))
    = (Status.conflict, ledger)
  rw [if_neg changed]

theorem first_record_is_retained (id value : Nat) (ledger : Ledger)
    (fresh : lookup id ledger = none) :
    lookup id (record id value ledger).2 = some value := by
  unfold record
  rw [fresh]
  change (if id = id then some value else lookup id ledger) = some value
  rw [if_pos rfl]

end EvidenceAccounting

/-- info: 'EvidenceAccounting.inclusive_counts_conserved' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceAccounting.inclusive_counts_conserved
/-- info: 'EvidenceAccounting.inclusive_underflow_rejected' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceAccounting.inclusive_underflow_rejected
/-- info: 'EvidenceAccounting.unknown_input_stays_unknown' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceAccounting.unknown_input_stays_unknown
/-- info: 'EvidenceAccounting.missing_output_is_not_zero' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceAccounting.missing_output_is_not_zero
/-- info: 'EvidenceAccounting.exact_replay_is_duplicate' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceAccounting.exact_replay_is_duplicate
/-- info: 'EvidenceAccounting.conflicting_replay_cannot_change_ledger' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceAccounting.conflicting_replay_cannot_change_ledger
/-- info: 'EvidenceAccounting.first_record_is_retained' does not depend on any axioms -/
#guard_msgs in
#print axioms EvidenceAccounting.first_record_is_retained
