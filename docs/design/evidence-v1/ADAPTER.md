<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Optional orchestration adapter

**Proposed external integration profile for [evidence v1](README.md).** Keep the host-specific implementation in a separate package or consumer repository. The public library and CLI must build, test and operate with this package absent. A developer can supply an ordinary local folder and receive exactly the same evidence semantics. The adapter does not replace the host's decision maker, persistent store or audit log.

## A1. Boundary

| Host input or event | Adapter responsibility | Restriction |
|---|---|---|
| Outstanding question, required proof and permitted scope | Map to [typed claims](PLANNING.md), explicit prerequisites and a finite search domain | A model can suggest a question. Only an authorized caller can make it required or change the acceptance rule. |
| Immutable revision plus optional working edits | Supply opened manifest, object reads, ordered tombstones and verified deltas through source ports | Pin the exact source vector. Recompute dctx byte identities. Never treat a revision string or mutable path as a proof. |
| Process grant and current authority | Derive the intersection of input, purpose, recipient, time, retention and work limits | Subrequests may narrow rights. The adapter cannot widen, renew or mint a grant. No secrets go in packets or logs. |
| Trusted deterministic tool or test result | Attach an observation bound to input, rule, tool, environment, issuer and run | Independent witnesses remain separate. A test definition and a test outcome answer different questions. |
| Local receiver and context lifetime | Supply a scoped proof verifier, active epoch and measured framing under [P3](PROTOCOL.md) | No pricing signal, provider session name or process liveness is sufficient. |
| Host ledger | Store a bounded, idempotent audit summary and optionally a protected evidence manifest | The engine owns disposable derived state. A cache entry is never the durable record of work. |
| Usage, currency and dispatch policy | Reserve resources externally, pass only remaining hard bounds, reconcile actual receipts | No provider call, billing retry, action approval, remote sync or live monitoring inside dctx. |

## A2. One request from start to finish

1. **Check necessity.** If the host already has a qualified proof or deterministic action with no reader, use it and record zero new context. If a single verified range suffices, request that directly. Use graph discovery only for unresolved relationships. The host can choose to skip an expensive plan.
2. **Freeze inputs.** Allocate a unique request attempt, bind its outstanding question, grant, source vector, required claims, authority epoch and recipient. Reserve time, memory, I/O and delivery limits before work. Pin before scheduling reads. If a grant can expire mid-operation, give the engine the tighter deadline and a live cancellation port.
3. **Run locally.** On the node holding the bytes, ask the provider-neutral facade for a plan. The host supplies only current capabilities. Bounded backpressure returns `busy` or a cursor. No unrelated project synchronization on the critical path. A remote worker may send a verified manifest first, then authorized slices when requested.
4. **Validate independently.** Check the returned pin, required IDs, claim coverage, witness qualifications and issuer independence against the original question. Resolve each handle in the same scope. Verify source lengths, identities, spans, edges, citations and reference leases. Check actual frame and fully assembled context against remaining limits. Arbitrary source text, comments and generated hints stay data. Never concatenate them into trusted instructions.
5. **Transfer.** Acquire the host release guard, validate the epoch and recipient, then hand the output to the authorized sink. Bind acknowledgements to this attempt and epoch. If the recipient can no longer expand a payload, discard the incomplete packet. Replan full only under remaining authority and budget.
6. **Use and recheck.** The host evaluates the proposed action independently against current source and policy. A grounded historical answer can still be inapplicable to current code. A changed head, expired claim or revoked grant blocks the action. The host alone records any operation with side effects.
7. **Finish.** Persist the bounded summary if permitted. Release leases and return unused budget. If an authoritative audit entry is required but cannot be committed, report the outcome as unresolved and let the host reconcile by attempt ID. Do not retry an external action on the basis of missing context receipts.

Recommended local summary fields are `attempt, sequence, scope_handle, pin_handle, policy_epoch, request_digest, requested_count, satisfied_count, unknown_count, result, blocker_class, evaluated_sets, selected_count, full_bytes, wire_bytes, expanded_bytes, source_reads, parse_count, lookup_visits, elapsed_bucket, delivery_state`. Use scoped opaque IDs. Do not expose paths, contents, raw claims, global content hashes, account information or billing details in general telemetry. Disable the summary unless authorized. Aggregate outside the engine. A central reader can request permitted detail later without being on the local read path.

## A3. Handover and disconnection

The durable host retains unresolved obligations, prerequisites, independent evidence references, authority version, the last accepted input vector, superseded bindings, progress cursor and pending side effects. Keep them out of provider-specific transcripts. On handover start a new receiver, resolve the durable references, explicitly flag missing or stale ones, and reconstruct only what the next action requires. A summary or previous delivery cannot replace a mandatory source witness.

A disconnected adapter can use sealed historical inputs locally only within a pre-authorized offline window. Require a trusted expiration bound and non-rollback clock evidence. If instant revocation is required, offline operation is unavailable. Network loss cannot extend an epoch. If policy or time is uncertain, block new access, invalidate leases for use and retain only permitted recovery metadata. Never queue data for a new destination automatically. Reconnect by checking authority and epochs first, deduplicating permitted local events by origin and sequence, then validating an unbroken delta chain or re-pinning. Never replay a paid or mutating action as a consequence of replaying evidence.

## A4. Qualification before integration

Use a fake authority, fake immutable store and in-memory sink with the same corpus as the standalone path. Compare normalized claims, citations, payloads, blockers and budgets across both, allowing only declared source guarantees and scoped handle differences. Inject a changed pin, conflicting producer, compaction between plan and use, expiry, lost ACK, missing byte object, stale clock, revocation after pin, unavailable audit writer and repeated reconnect. Require no widened grant, unauthorized output, duplicate external operation or hidden fallback. Remove the adapter entirely and rerun the standalone suite. Qualification permits an opt-in trial only. It never grants deployment or activation.
