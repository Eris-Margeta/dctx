# SPDX-License-Identifier: Apache-2.0
# MODELS: crates/dctx/src/evidence/domain/delivery.rs; crates/dctx/src/evidence/domain/accounting.rs at 72e478c5f68b0f3a3bf22313f79d3303bbd1e182
import Base
import ./Evidence.bend as E

def ref(+stage: U32, +binding: U32, +now: U32, +until: U32, +lease: U32) -> (List<U32> & List<U32>):
  ([0, stage, binding, now, until, lease], [E.reference(stage, binding, now, until, lease)])

def ack(+transferred: U32, +now: U32, +expiry: U32) -> (List<U32> & List<U32>):
  ([1, transferred, now, expiry], [E.acknowledge(transferred, now, expiry)])

def ledger(+prior: U32, +increment: U32) -> (List<U32> & List<U32>):
  ([2, prior, increment], E.add_receipt(prior, increment))

def price(+left: U32, +right: U32, +rate: U32) -> (List<U32> & List<U32>):
  ([3, left, right, rate], E.two_rates(left, right, rate))

def inclusive(+total: U32, +read: U32, +write: U32) -> (List<U32> & List<U32>):
  ([4, total, read, write], E.inclusive(total, read, write))

def main() -> List<(List<U32> & List<U32>)>:
  [ ref(0, 0, 5, 10, 10)
  , ref(1, 0, 5, 10, 10)
  , ref(2, 0, 5, 10, 0)
  , ref(2, 0, 5, 10, 9)
  , ref(2, 0, 5, 10, 10)
  , ref(2, 0, 5, 5, 10)
  , ref(2, 0, 5, 300005, 300005)
  , ref(2, 0, 5, 300006, 300006)
  , ref(2, 0, 5, 10, 300006)
  , ref(2, 1, 5, 10, 10)
  , ref(2, 2, 5, 10, 10)
  , ref(2, 3, 5, 10, 10)
  , ack(0, 9, 10)
  , ack(1, 9, 10)
  , ack(1, 10, 10)
  , ledger(7, 2)
  , ledger(4294967295, 0)
  , ledger(4294967295, 1)
  , price(3, 2, 10)
  , price(4294967295, 0, 4294967295)
  , price(4294967295, 4294967295, 4294967295)
  , inclusive(100, 70, 10)
  , inclusive(80, 70, 10)
  , inclusive(79, 70, 10)
  ]
