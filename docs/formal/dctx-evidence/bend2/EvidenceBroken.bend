# SPDX-License-Identifier: Apache-2.0
# MODELS: crates/dctx/src/evidence/domain/delivery.rs; crates/dctx/src/evidence/domain/accounting.rs at 8f4852a58e0fe1a0c1ca67374252a30ff03548e7
# Negative control: carry delivery into the new epoch.
import Base

# Results: 0 miss, 1 eligible, 2 invalid, 3 stale, 4 recorded, 5 overflow, 6 counter mismatch.
# The model's domain is one offered payload, one receiver and one fresh reference check.
def choose(test: Bool, yes: U32, no: U32) -> U32:
  match test:
    case True{}:
      yes
    case False{}:
      no

def choose_pair(test: Bool, yes: List<U32>, no: List<U32>) -> List<U32>:
  match test:
    case True{}:
      yes
    case False{}:
      no

def reference(stage: U32, +binding: U32, +now: U32, +until: U32, +lease: U32) -> U32:
  +ceiling = U32.add(now, 300000)
  choose(U32.is_le(2, binding), 3,
    choose(Bool.and(U32.is_lt(now, until), U32.is_le(until, ceiling)),
      choose(U32.is_eq(stage, 2),
        choose(Bool.and(U32.is_le(until, lease), U32.is_le(lease, ceiling)), 1, 0),
        0),
      2))

def acknowledge(transferred: U32, now: U32, expiry: U32) -> U32:
  choose(Bool.and(U32.is_eq(transferred, 1), U32.is_lt(now, expiry)), 4, 3)

# Eight little-endian 16-bit limbs. The ninth carry refuses an admission.
# 4294967295 is a table sentinel for a full-width Rust maximum.
type Carry is Type:
  Carried{carry: U32, limbs: List<U32>}

def keep_digit(digit: U32, result: Carry) -> Carry:
  match result:
    case Carried{carry, limbs}:
      Carried{carry, Con{digit, limbs}}

def add_limbs(left: List<U32>, right: List<U32>, carry: U32) -> Carry:
  match left right:
    case Nil{} Nil{}:
      Carried{carry, []}
    case Con{a, at} Con{b, bt}:
      +sum = U32.add(U32.add(a, b), carry)
      keep_digit(U32.mod(sum, 65536), add_limbs(at, bt, U32.div(sum, 65536)))
    case _ _:
      Carried{1, []}

def small_amount(+x: U32) -> List<U32>:
  [U32.mod(x, 65536), U32.div(x, 65536), 0, 0, 0, 0, 0, 0]

def amount(+x: U32) -> List<U32>:
  choose_pair(U32.is_eq(x, 4294967295),
    [65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535], small_amount(x))

def settle(prior: List<U32>, result: Carry) -> List<U32>:
  match result:
    case Carried{carry, limbs}:
      choose_pair(U32.is_eq(carry, 0), Con{4, limbs}, Con{5, prior})

def add_receipt(+prior: U32, next: U32) -> List<U32>:
  settle(amount(prior), add_limbs(amount(prior), amount(next), 0))

# Tested products are either small, zero, or (2^64-1)^2.
# The large square is 2^128 - 2*2^64 + 1 in the base above.
def product(+quantity: U32, +rate: U32) -> List<U32>:
  choose_pair(Bool.and(U32.is_eq(quantity, 4294967295), U32.is_eq(rate, 4294967295)),
    [1, 0, 0, 0, 65534, 65535, 65535, 65535],
    small_amount(U32.mul(quantity, rate)))

def two_rates(left: U32, right: U32, +rate: U32) -> List<U32>:
  settle(small_amount(0), add_limbs(product(left, rate), product(right, rate), 0))

def inclusive(+total: U32, +read: U32, +write: U32) -> List<U32>:
  +cached = U32.add(read, write)
  # Fixed test card: uncached 10, read 2, write 15, with no output or fixed fee.
  choose_pair(U32.is_le(cached, total),
    [4, U32.add(U32.mul(U32.sub(total, cached), 10),
               U32.add(U32.mul(read, 2), U32.mul(write, 15)))],
    [6, 0])

law offered_without_ack_is_ineligible:
  {reference(1, 0, 5, 10, 10) == 0 : U32}
def offered_without_ack_is_ineligible():
  {==}

law lease_at_use_deadline_is_eligible:
  {reference(2, 0, 5, 10, 10) == 1 : U32}
def lease_at_use_deadline_is_eligible():
  {==}

law fresh_epoch_loses_acked_bytes:
  {reference(2, 1, 5, 10, 10) == 0 : U32}
def fresh_epoch_loses_acked_bytes():
  {==}

law ack_at_expiry_is_stale:
  {acknowledge(1, 10, 10) == 3 : U32}
def ack_at_expiry_is_stale():
  {==}

law overflow_preserves_prior_total:
  {add_receipt(4294967295, 1) == [5, 65535, 65535, 65535, 65535, 65535, 65535, 65535, 65535] : List<U32>}
def overflow_preserves_prior_total():
  {==}

law inclusive_subsets_are_disjoint:
  {inclusive(100, 70, 10) == [4, 490] : List<U32>}
def inclusive_subsets_are_disjoint():
  {==}
