<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Bend 2 evidence predictions

This is the executable-model leg of [Holy Trinity Testing](https://github.com/Eris-Margeta/holy-trinity-testing).
[Evidence.bend](Evidence.bend) checks six concrete laws and
[EvidenceTable.bend](EvidenceTable.bend) generates 24 predictions. The Rust
integration test feeds every row into the public delivery and accounting APIs.
The negative model removes the epoch guard from reference eligibility and must
fail at `fresh_epoch_loses_acked_bytes`.

## Run locally

From the repository root, clone the pinned compiler into an ignored directory
if it is missing. Use a local Bun executable. The reference harness CI uses Bun
1.4.5.

```sh
mkdir -p target/bend-tools
git clone --depth 1 --branch v2.0.40 https://github.com/HigherOrderCO/Bend.git target/bend-tools/Bend-v2.0.40
git -C target/bend-tools/Bend-v2.0.40 rev-parse HEAD
sh docs/formal/dctx-evidence/bend2/check.sh
cargo test --locked -p dctx --test bend2_predictions
```

The expected compiler revision is `624dd9f4607cd29b0871a9b96d413bfb11e92f52`.
CI can provide its pinned Bend 2 launcher with `BEND=/absolute/path/to/bend`.
The runner disables Bend telemetry, uses a disposable home and compares the
model output byte for byte with [predictions.txt](predictions.txt). After a
reviewed model change, regenerate the file directly from the pinned compiler.

```sh
BEND_NO_TELEMETRY=1 bun target/bend-tools/Bend-v2.0.40/bend2/main.ts \
  docs/formal/dctx-evidence/bend2/EvidenceTable.bend \
  > docs/formal/dctx-evidence/bend2/predictions.txt
```

## Prediction inputs

| Row tag | Inputs | Prediction |
|---|---|---|
| 0 | Transport stage, binding, current time, use deadline, lease deadline | Eligibility, miss, invalid window or stale grant |
| 1 | Transferred flag, acknowledgement time, offer expiry | Recorded or stale |
| 2 | Prior exact observed amount and increment | Admission status and the resulting exact total |
| 3 | Two disjoint quantities and a common rate | Admission status and exact total, with zero used in the row when no receipt was admitted |
| 4 | Inclusive input and two cache subsets | Admission status and exact non-overlapping charge, with zero in the row when no receipt was admitted |

Transport stages are prepared, transferred and acknowledged (0–2). Bindings are
current, fresh after reset, old after reset and an old grant used against a
reconnection (0–3). A zero lease deadline represents an absent verifier
decision. Status codes 0–6 mean miss, eligible, invalid, stale, recorded,
overflow and counter mismatch. Cost rows 2–3 encode u128 totals as eight
little-endian 16-bit limbs. The input sentinel 4294967295 expands to u128::MAX
for row 2 and u64::MAX for row 3. The priced cases cover small products, zero
and the exact square of u64::MAX.

These are finite examples for one receiver, one payload, an injected verifier
and fixed synthetic rate cards. The Rust replay does not perform transfers or
billing. The table does not qualify network transport, verifier implementation,
durable accounting, arbitrary quantities or universal correctness.
