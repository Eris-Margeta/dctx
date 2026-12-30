<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Evidence API and receiver protocol

**Proposed surface for [evidence v1](README.md).** Keep the [engine boundary](../../PHILOSOPHY.md). One implementation owns authorization, pinning, claims, rendering, sizing, cursor validation and delivery state. Existing commands, RPC v1 and wrapper goldens are unchanged. The new surface is opt-in. The commands below are interface examples for a future build.

## P1. Library

Extend the Rust facade with a feature-gated `dctx::evidence` module. Use opaque session-bound types and owned result records, fallible operations, non-exhaustive result enums and builders with explicit defaults. Use the existing source, policy, cancellation, clock, storage and sink ports. Add immutable membership, changes, authority, receipt verification and final-token measurement as negotiated capabilities. No mandatory provider SDK, async runtime, workspace database or C ABI.

```text
Session.evidence(options)                        -> EvidenceSession
EvidenceSession.capabilities()                  -> Capabilities
EvidenceSession.pin(selector, limits)           -> Pin
EvidenceSession.advance(base, delta, limits)    -> Pin | Incomplete
EvidenceSession.plan(pin, request)              -> Plan | Blocked
EvidenceSession.emit(plan, receiver?, sink)     -> Offer | Blocked
EvidenceSession.ack(offer_id, receipt)          -> DeliveryState
EvidenceSession.reset(receiver, expected_epoch) -> NewEpoch
EvidenceSession.resume(cursor, limits)          -> Pin | Plan | Incomplete
EvidenceSession.close()                         -> CloseReport
```

Every operation can also return a typed error. `plan` produces no source output, retention or delivery claim. An emitter validates live policy and dependencies after planning, negotiates any reference modes, preflights exact bytes, transfers under the release guard and only then records an offer. Recheck on retries. `Plan` is single-use, cannot be serialized as authority and expires with its pin. Closing releases resources and invalidates local receipts. Readers hold immutable pins while leased. Mutation, reset and transfer on one session serialize. A caller wanting parallel work opens bounded independent sessions.

## P2. CLI and local clients

- `dctx evidence --place . --request -` reads one request from stdin. Default mode is local, ephemeral, full delivery. CLI selects one explicit project and does not modify it. A human shortcut `dctx evidence --place . --range src/lib.rs 0 14 --max-bytes 8192` constructs the same capture request as below. The end offset is exclusive. A missing file, unavailable bytes or smaller span cannot silently succeed.
- `dctx evidence --place . --stdio` is a distinct, negotiated NDJSON profile for repeated operations. One synchronous session per pipe. No listening socket. `hello` first, no implicit auto-retry or profile downgrade. Keep [RPC v1](../../protocol/README.md) usable unmodified. Other-language libraries select their pinned executable per [binary scopes](../../SCOPES.md), transport only and return the engine's exact answer. Future integration into RPC requires explicit version negotiation and parity tests.
- A local developer with a small file can send a range once with no index. A repeated editor session can pin a capture, apply validated editor overlays through the library, then ask for the same declaration after edits. An untrusted edit list triggers validation of the underlying scope. For a disconnected checkout name an existing authorized pin, refuse any missing bytes and never attempt a fetch.
- Standalone CLI writes one bounded JSON frame to stdout and diagnostics to separately bounded stderr. Optionally add a human renderer only after equivalent evidence and budgeting tests. Never embed chat instructions, execute source or interpret terminal escapes from payload. Keep request bodies off command lines by default.

### Standalone storage and recovery

The CLI starts with `--storage ephemeral`. Opt into `--storage managed` for validated local reuse under the [current binary scope](../../SCOPES.md), with an optional lower `--cache-max-bytes N`. Use the existing administrator boundary for status and cleanup. An evidence partition must be visible to quota accounting and protected from older collectors before managed mode is advertised. The library receives the corresponding cache port explicitly.

1. Select the smallest relevant project under `--place`. File arguments are relative to that root. For a known file, an exact range requires neither a graph nor a scan of unrelated bodies. A request using an unsupported absolute target returns `invalid` before discovery. A human diagnostic explains the remedy without repeating private input.
2. Ask for the same declaration after editing an unrelated file. A managed run revalidates the scope and can reuse clean local facts. A new process still sends full content. Within a stream, reuse a pin handle to keep answering the **old** view. Request a new capture to include edits. On a disconnected machine, use only a pin whose bytes remain available and authorized.
3. If an index cannot fit, report the limiting resource, the permitted minimum reservation when known, and whether narrower scope, ephemeral mode or a direct read could answer the question. Never require a repository-wide snapshot before a direct read. Never automatically delete a prior snapshot to force a query through, increase a quota, retry a different query, hide a cache failure or advise GC when protected leases account for all space. Normal eviction follows the configured retention policy.
4. An optional `--explain` diagnostic reports the selected source guarantee, reasons for each reuse decision, affected scope, retained versus reclaimable and reserved bytes, validation and parse counts, evidence gaps and effective limits. Emit separately bounded, authorized metadata on stderr only. No raw text or cross-project counters. Silent mode disables diagnostics. A corrupt durable cache is a typed error until the caller explicitly chooses recovery or a different storage mode.

### Wire examples

Proposed request for a captured range, with UTF-8 bytes `pub fn a() {}` followed by LF in the fixture file.

```json
{"v":1,"id":"q1","op":"packet","source":{"mode":"captured"},"claims":[{"id":"a","kind":"range","path":"src/lib.rs","start":0,"end":14}],"limits":{"wire_bytes":8192,"expanded_bytes":8192},"delivery":"full"}
```

The [complete response fixture](range-ready.json) fixes the proposed direct-range wire layout. For this single-file projection the source and projection handles are computed from the authorized input. The mandatory range has only one admissible selection. The raw-range witness uses a file occurrence with its path, object and interval. No parser or resolver participates. For this full-file range, the `source` chunk uses target `m:src/lib.rs` and the existing location-line convention. The 14 raw bytes become 29 bytes with the location. The whole frame takes 1,145 bytes including LF. A wire cap of 1,144 blocks this representation. Keep the full proof at the host when it is the authorized verifier. Its reader may need only the cited source text. Charge both transfers separately and never treat the excerpt alone as a verified packet.

Minimal refusal when a complete claim cannot be established and no disclosure about the missing target is allowed.

```json
{"v":1,"id":"q1","status":"blocked","reason":"unavailable"}
```

### Frame contract

UTF-8 JSON object per line, one final LF. Limit input to 1,048,576 bytes before LF. Drain oversized frames, reject duplicate keys, invalid Unicode, unknown request fields, unsupported versions, trailing data and non-integral numbers. Max depth 16, 64 claims, 256 direct dependencies and 128-byte ASCII request, claim and handle names using letters, digits, dot, underscore and hyphen. Relative paths follow [identity v1](../contracts/IDENTITY-v1.md) and are at most 4,096 UTF-8 bytes. Numeric counters are nonnegative integers at most 2^53−1 on JSON. Use larger internal counters with checked conversion. Reject duplicate IDs within a claim list or cyclic unsupported definitions. Repeated correlation IDs confer no idempotency.

- Every request has `v`, `id` and `op`. `hello` returns major/minor, enabled operations, predicates, pin formats, methods, freshness, delivery modes, measurement modes and hard ceilings. Missing required capabilities produce `unsupported` before reading source. An absent required field is an error. Future additive response fields can be ignored only when informational. Unknown status, proof method, reason or required feature must never upgrade to success.
- `packet` combines pin, plan and emit. `source` is `{mode: captured|strict_live}` for a permitted directory, or `{mode: sealed|captured, pin: handle}` for an existing pin. Omitted universe means the exact authorized projection of that input. An atomic claim requires `sealed` and a qualified adapter. No unrestricted path or storage locator may be smuggled in a handle.
- `claims` is nonempty. Each has `id`, `kind` and fields below. Optional `requires` lists other claim IDs, `groups` is a positive integer defaulting to 1 and `methods` can narrow the engine's accepted evidence methods. Resolve a claim by conjunction of its predicate and all its prerequisites. Explicit membership, site and occurrence handles are scoped references to engine data. An untrusted string cannot add a witness.
- `limits` requires positive `wire_bytes` and `expanded_bytes`, each capped at 1 MiB by default. Optional positive limits `estimated_tokens`, `exact_tokens`, `evaluations`, `work_units` and `deadline_ms` can tighten [operation ceilings](VIEWS.md). An admitted request must satisfy every bound. If a refusal cannot fit, emit no oversized stdout, return a bounded control error and end the stream when the reply cannot be framed. In-process errors use the typed result channel.
- `delivery` is `full` or `allow_refs`. The latter requires a session-bound `receiver` handle and `epoch`. Without a trusted agreement for this exact destination, use full delivery or report that it will not fit. No caller-supplied `cached=true` equivalent.
- In the stream, `pin(source,limits)` returns a leased handle and guarantees, `resume(cursor,limits)` resumes a bounded operation, `ack(offer,receiver,epoch,accepted)` records transport acceptance of an offered subset, `reset(receiver,epoch)` invalidates it, `close` drains one session. Parenthesized items are required named JSON keys. `accepted` is a duplicate-free array of offered full payload IDs. An ordinary pipe can acknowledge receipt but cannot assert a provider's active context. Incremental authoritative changes and receiver attestations are library capabilities until a trusted host profile is qualified.

| Claim kind | Required extra fields |
|---|---|
| `range` | `path, start, end` with `0 <= start <= end <= object length` |
| `declaration` | `path, symbol` with explicit enclosing scope when needed for uniqueness |
| `relation` | `from, site, edge, to` with occurrence and site handles and a supported edge kind |
| `observation` | `subject, run, outcome` with externally verified input bindings |
| `all`, `absent` | `domain, predicate` where the domain names a finite pinned set and the predicate is a supported non-quantified claim template with one bound occurrence slot |

A `ready` response includes these fields in declaration order. Compact JSON, literal UTF-8 other than mandatory escaping, lower-case hex in necessary control escapes, decimal integers, LF. Stable arrays ordered by ID except source dependencies ordered by their semantic search order. A receiver must reject missing or duplicated records. No host paths, times, random session values or per-query costs in the stable source payload.

```text
v, id, status, pin, guarantee, projection, coverage,
claims[{id,state,witness_ids,fragment_ids}],
witnesses[{id,method,producer,revision,environment,inputs,issuer,coverage,
           occurrences,sites,edges,domain_proof}],
fragments[{id,role,payload_id,citations,requires,mode,content?}],
omissions[{reason,count,lower_bound}], objective, optimality, evaluations,
offer?, receiver_epoch?, next?
```

Use the [evidence tuples](PLANNING.md) for proof records, with opaque scoped handles for authorized out-of-line certificates. Include enough authorized data or resolvable local handles for independent checking. Missing handles block verification. Full payloads carry content. References carry the same payload ID and citations, omit content, and identify the current receiver epoch. `next` can continue optional exploration only. Count the complete actual frame, including correlation and reserved fixed-length offer ID, once. For the expanded limit substitute each reference's exact full representation and re-encode. Return measured byte counts out of band to avoid a self-referential length field. Model context bounds remain separate.

Freeze search statistics and optimality status before the final sizing pass. During search use a lower bound for variable control-field lengths for pruning. For an exhaustive result, re-evaluate contenders against the same final metadata before declaring the minimum. A bounded run may conservatively reserve the maximum allowed metadata and report a feasible result. Re-encode the winner and check all caps again. If no winner survives and completeness is unproven, return `search_limit`. Include replay or re-render work under the original operation ceilings.

A blocker has `v,id,status,reason` and optionally permitted claim states, deficits or an opaque cursor. A cursor binds scope, epoch, pin, normalized request, operation, order, next offset, remaining work, expiry and schema. Validate these against server-side session state. Reject replay after consumption, reordering, policy drift, expiry or pin loss. Never combine pages across revisions. Use [existing numeric categories](../../CLI-EXIT-CODES.md) for one-shot execution.

| Exit | New operation outcome | Caller action |
|---|---|---|
| 0 | `ready` or a successful control operation | Validate the complete frame. Process exit alone cannot establish delivery. |
| 1 | `blocked` with `unknown, unavailable, ambiguous, refuted, incomplete, missing_input` | Narrow or obtain qualified evidence. No automatic widening. |
| 2 | `error` with `invalid, unsupported, stale, stale_cursor, budget, reset_required` | Correct inputs, re-pin, explicitly reset or renegotiate. |
| 3 | `error` with `busy, limit, search_limit, cancelled, corrupt, io` | Resume when a valid cursor exists or stop. Retry only within a host grant. |

A stream reports the same status in each frame. Correlation failure uses null ID. Clean EOF ends the stream. Pipe failure leaves all unconfirmed deliveries untrusted. No extra round trip may occur silently. Register schema fixtures, canonical encodings, field lengths and capability tests before stabilizing the API. Version major for incompatible semantics, minor for negotiated optional additions. Keep transport, proof, identity and cache versions independent.

## P3. Delivery is a state machine

Keep legacy [ContextSessions](../../CONTEXT.md) unchanged. Default to full self-contained packets. A new receiver contract is scoped by principal, project, purpose, audience, session instance, receiving process incarnation, destination/model configuration, context window identity, epoch, format and payload ID. Use opaque local handles. Untrusted callers cannot select another receiver's scope. A content digest proves equality only.

| Fact | Who records it | Allowed use |
|---|---|---|
| Fact or rendering cached locally | dctx cache | Save local computation after dependency validation |
| Offered | Engine after transfer | Track an outstanding receipt within a bound |
| Delivered | Exact receiver acknowledges specific full IDs for this offer and epoch | Transport accounting only |
| Reconstructible | Trusted receiver pins acknowledged bytes and agrees to lossless expansion through use | Transfer references to this receiver, which must expand and verify before use |
| Resident in active context | Trusted host proves the exact current visible sequence and retains that guarantee through use | Omit retransmission to that particular active context only |
| Provider cache or usage | Provider receipt mapped by the host | Cost accounting only |

For a reference, require current authorization, current evidence binding, same receiver scope, acknowledged payload, unexpired lease and either verified expansion or active-context proof appropriate to the final sink. A bare ID in model text is unusable. If the recipient cannot make this guarantee, send full bytes. The engine rechecks before release. The host checks again before use. A failed expansion discards the packet and may request a separately budgeted full replacement.

Use a unique offer per attempt. Exact duplicate acknowledgements are idempotent. Reject foreign, unknown, conflicting or late acknowledgements and ACKs for unoffered IDs. Only the acknowledged subset advances. Store at most 128 receivers per session, 4,096 payload IDs and 16 outstanding offers per receiver, subject to the heap cap. On expiry, memory pressure or uncertainty forget proof and default to full. Never evict an active expansion lease without invalidating the affected plan. No unbounded send log or receipt wait. A timeout is a local miss on the next request.

Reset advances the epoch by compare-and-swap and drops delivery, residency, pending offers and plans. Compaction, receiver eviction, model or template change, context fork, restart, disconnect, unknown stream position and policy change force a reset or a new receiver identity. A restart uses a fresh incarnation even if epoch numbers repeat. No delivery state survives crash in v1. A pin change requires re-proving all dependencies. Carry forward only independently reauthorized, byte-identical retained payloads under the same valid receiver contract. Tombstones remove invalid old bindings. No assumption that a model can forget old facts. On conflicting history, require a clean context.

## P4. Pricing

A host can render stable project content before variable excerpts and keep volatile evidence metadata in a separate checked envelope. Measure both. Provider prefix reuse can depend on the exact rendered prefix and settings, as described in [OpenAI's prompt caching guide](https://developers.openai.com/api/docs/guides/prompt-caching). Other integrations expose distinct read, write and input counters, as in [Claude's prompt caching guide](https://platform.claude.com/docs/en/build-with-claude/prompt-caching). Keep these mappings outside dctx.

For each billed attempt, map receipts to disjoint categories using a versioned provider adapter. Compute `sum(quantity × unit_rate) + fixed fees` with exact rational rates, declared currency and explicit rounding at the provider's billing boundary. Track observed charges, list-price equivalent, subscription allocation and forecast separately. Do not double count an inclusive input total with a cached subset. Record unknown counters or absent receipts as unknown. Deduplicate receipt IDs and retain outstanding exposure in the host. A retry of context assembly cannot authorize a second paid request. Include source lookup, prefix creation, repeats, retries, tool schemas, history replay and output in whole-task comparisons.
