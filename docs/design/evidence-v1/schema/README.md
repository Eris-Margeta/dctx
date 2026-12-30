<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Evidence v1 wire schema

[Draft 2020-12 schema](evidence-v1.schema.json) for the current [evidence protocol](../PROTOCOL.md). Use `#/$defs/requestFrame` for request frames, `#/$defs/replyFrame` for replies, or the document root when accepting either direction. The schema covers packet requests, successful packets, blockers, errors, and the `hello` and `close` controls.

The local CLI advertises `full` delivery and returns a self-contained frame when a well-formed `allow_refs` request permits that fallback. Only a trusted host can emit references, an `offer` or a `receiver_epoch`. A full fragment carries `content`. A reference omits `content` and requires a receiver epoch. A host offer applies to the full fragments in its frame. An all-reference packet has no offer. Validate current grants and reference leases before using any packet or retained bytes.

Schema validation operates on the decoded JSON value. Frame size, decoded UTF-8 byte lengths, framing, duplicate keys and numeric spelling require transport and runtime checks. The engine also checks UTF-8 boundaries, distinct required IDs, interval order, authorized paths, claim bindings, object identities, witness links, receipt scope, active leases, and wire and expansion budgets. A valid shape does not establish a proof, authenticate a receiver or authorize a transfer. Prospective operations and predicates in the design require a future negotiated capability.

## Verify fixtures

From the repository root, with the evidence-enabled release CLI already built and `jsonschema` available in the test Python environment, run the following command.

```sh
DCTX_TEST_BIN="$PWD/target/release/dctx-cli" \
  python3 -B docs/design/evidence-v1/schema/verify.py
```

The verification uses disposable source and home directories. It validates captured, strict-live, declaration, relation, stream and refusal frames from the executable and checks the existing [range golden](../range-ready.json). Host offer and reference shapes are exercised with fixtures because the local CLI does not negotiate them.
