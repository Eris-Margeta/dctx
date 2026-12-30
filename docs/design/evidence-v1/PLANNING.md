<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Evidence and packet selection

**Target for [evidence v1](README.md).** A packet answers a finite question over a named projection. It can certify which witnesses it contains under a declared rule. It cannot certify that an arbitrary program is correct, that every relevant question was asked or that an agent understood the result.

## E1. Ask for claims

The caller supplies stable local claim names, required predicates, allowed witness kinds, minimum distinct issuer groups, explicit universe, optional prerequisites and source guarantees. A bare string, model suggestion or existing `find` result may discover candidate subjects. The caller must bind the intended occurrence before a claim becomes required. Never turn “first match” into “exact match”.

| Predicate | Necessary evidence |
|---|---|
| `range` | Exact file object and authorized half-open byte interval. A truncated excerpt proves only the returned interval. |
| `declaration` | Unique occurrence in the declared lookup scope, parser provenance, defining span and applicable build configuration. |
| `relation` | One specific edge of the requested kind, both endpoints, site and a resolver witness accepted by the predicate. |
| `observation` | Named external observation tied to exact inputs, environment, tool, issuer, run and outcome. Valid only for that execution. |
| `all` or `absent` | Complete finite domain certificate with search rule, scope, consulted memberships, input references, coverage and exhausted frontier. `all` also needs witnesses for each match. |

The initial standalone implementation needs only `range` and `declaration`. Advertise others individually. Unsupported claims return `unsupported`. A text search for “no calls” can establish lexical absence under its own rule only. A complete absence over an empty authorized projection cannot be generalized to a whole project.

## E2. Identity and provenance

Use the [existing identity framing](../contracts/IDENTITY-v1.md) and exact [view](VIEWS.md). The following tuples specify field order and semantic dependencies. Keep internal reusable records separate from view-bound response proofs. Publish the domain registry and byte fixtures before cross-engine reuse.

```text
Occurrence = (view, root_slot, relative_path, object_key, extractor_key,
              kind, local_id, start_byte, end_byte)
Site       = (file_occurrence, reference_kind, start_byte, end_byte, ordinal)
Witness    = (method, producer_id, producer_revision, configuration_digest,
              input_set_digest, coverage, issuer_group, observation_id?)
Edge       = (kind, from_occurrence, site, to_occurrence, witness_id, confidence)
Lookup     = (site, ordered_scope_keys, membership_digests, rule_revision,
              candidates_or_opaque_gap, outcome)
Fragment   = (role, payload_id, occurrences, span_list, rendering_revision,
              supporting_witnesses, claim_ids, prerequisite_ids)
```

- Use byte offsets into the exact object, zero-based and end-exclusive. Report one-based inclusive line numbers derived by counting LF and preserving CRLF and non-ASCII bytes. Mark a zero-length range explicitly. Reject split code points in text mode. Reject unsupported binary data with a typed reason. No inferred line range from a whole node when rendering a subrange.
- Stable display IDs may survive a reindex. The proof binds the occurrence. A moved or renamed declaration gets a fresh occurrence. A suggested same-symbol mapping is advisory. Two calls on the same line have different sites. A reverse lookup points to the same edge with a traversal direction. Dense segment indexes, names, filenames and line numbers alone are never evidence IDs.
- Distinguish `contains`, `imports`, `reexports`, `calls`, `implements`, `uses-type`, `tests` and `documents`. A test referencing code does not establish that it passed. Emit an unresolved lookup with no target when binding fails. Never invent a destination node. Conflicting qualified witnesses require resolution or produce `unknown`.
- `exact` needs a verified rule within its supported scope. `typed` needs a qualified binder with its receiver, build inputs and limitations. Require explicit acceptance of that method. `name`, `guess`, similarity and generated commentary are discovery aids only. A trace demonstrates an observed edge for a run. It cannot prove universal dispatch or exhaustiveness. An unmodeled dynamic loader leaves an open frontier for affected universal questions.
- Separate a payload's [chunk ID](../../CONTEXT.md) from the evidence that assigns it meaning. A retained identical payload may be reused after a view change only after recalculating the current proof and checking its scope. A payload hit cannot substitute for a fresh claim. Deliver new bindings and tombstones independently of payload bytes. No reusable global content identifier crosses an unapproved boundary.
- Issue groups come from trusted authority, never the number of copies, tools or labels supplied in a prompt. Two copies of a test report share one group. When independence matters, require distinct groups per claim and prohibit a producer from approving its own result where configured.

## E3. Truth and omissions

Report the state of each claim separately from whether its witnesses fit. `satisfied` means approved witnesses in the packet, `refuted` means an approved counterexample, `unknown` means unresolved, and `unavailable` hides information outside policy. A positive fact can be proved with one sufficient witness even if unrelated discovery was partial. For `absent` and `all`, uncertainty anywhere inside the quantified universe defeats the proof. A counterexample can refute a universal without examining everything.

Keep coverage `complete | partial | unknown` per relevant domain. Account for all authorized candidates as selected, redundant, optional omitted, unsupported, unresolved or deferred. Allowed diagnostics distinguish missing input, ambiguity, parse gap, dynamic scope, stale dependency, truncated range, expired grant, work limit, byte limit and missing resident. Report exact omitted counts only when the permitted universe was fully counted. Otherwise give a lower bound or null. Forbidden content, counts and paths are excluded even from diagnostics. For callers without existence rights, map hidden and possibly nonexistent targets to the same opaque response before ranking.

A successful packet includes every required claim, its proof, dependencies and authorization. Empty output, headings, continuations, partial pages and metadata-only answers never count as a successful body. Missing optional facts can be reported separately. A negative answer to an affirmative claim is a blocker for that request. A request to establish a negative claim can succeed. Partial diagnostic reports never carry a `ready` flag or reusable delivery receipts.

## E4. Solve only the permitted problem

Let U be required claims and F the **authorized, verified** finite candidates. A fragment i supplies pairs (claim, qualified issuer group) and requires a set P(i) of other fragments. Compile conjunctive requirements into separate claims. Encode alternative bundles by a candidate requiring all its prerequisites. Collapse prerequisite cycles into indivisible components, reject unsupported cycles of evidence that justify themselves without a base witness.

```text
choose S subset of F
for i in S, P(i) subset of S
for each u in U, |union of groups(i,u) over i in S| >= demand(u)
for each selected i, representation(i) in {full, valid_reference}
for each resource r, measured_r(render(S), expand(S), host) <= budget_r
```

A reference needs the [receiver contract](PROTOCOL.md). If a recipient requires full context, only full representations are feasible. Include a reference only when it is safe and actually cheaper under the objective. Packet bounds count the actual encoded fields, headers, escaping, evidence, reference bytes, omission records, citations, trailing LF and required framing. Reserve space for the host's instructions, tools, existing conversation, reply and safety margin separately. An expanded context can exceed its limit while a reference fits on the wire. Recalculate both. Never add token counts for separately tokenized snippets to prove an exact joined count. Without an exact final tokenizer or a certified conservative bound, reject a hard token constraint. The [existing estimate](../../CONTEXT.md) can guide an explicitly estimated budget only.

For the default standalone objective minimize lexicographically `(wire_bytes, expanded_bytes, number_of_fragments, sorted_ids_and_modes)` over feasible choices. Stable order is bytewise UTF-8. Evaluate sorted full renderings, including any nonadditive costs. A host may supply a versioned nonnegative integer cost model for marginal delivery, verification and waiting. It must include its units, rounding and missing-data behavior, freeze predictions for the request, use checked sums and use the standalone tuple as tie-breaker. Do not mix currency and milliseconds without an explicit exchange weight. No fee prediction may relax a hard constraint. A saved provider token is not automatically a saved dollar.

1. Filter authority and quality first. Remove exact duplicates only if they have interchangeable prerequisites, coverage, independence and representation options. A cheaper snippet with the same text may lack the necessary citation.
2. Enumerate small problems if the product of choices (skip plus allowed modes) fits the evaluation budget. Otherwise start with the whole permitted closure where feasible and a second seed built by greatest additional required group coverage per incremental byte, including prerequisites. Break ties by IDs. Try deletions and swaps in stable order. Always revalidate a candidate by full rendering and independent coverage checks.
3. Search remaining states in deterministic order, using only proven admissible bounds for pruning. The zero lower bound is safe. Report `optimal` only after exhaustion or a valid certificate for the enumerated universe. For a complete but unproven incumbent report `feasible` with evaluation count and bound. The hard caller deadline can cancel with `limit`. It cannot change a proven answer into a guess.
4. Distinguish a proved coverage gap, a proved budget failure, and `search_limit` with no complete incumbent. If discovery was capped and no packet fits, do not claim global impossibility. When feasible, return a permitted minimum budget for the binding constraint with other limits fixed. Never claim that independent minima are jointly achievable.
5. The host can narrow the claim set at an explicit interface or approve more resources. It must revalidate the union and dependencies before treating split evidence as complete. No silent widening of access, spending of tokens or fallback to an unrelated hit.

A caller can request a separate optional exploration page after the mandatory packet. Keep the two budgets separate. A workflow that only needs the outcome of an existing deterministic test can consume its checked observation directly. Sending a model a packet is never required.

## E5. Worked decision

Suppose fragments A and B cost 52 and 44 bytes. Together they cover the entry and its bound edge. An alternative C covers both for 81 bytes, but requires a 25-byte configuration witness D. A test E adds 39 bytes and a fixed envelope costs 20. The cheapest cold packet costs **155** bytes (A, B, E). C, D, E costs 165. Under a 105-byte cap, two valid 9-byte references to A and B allow a **77** byte transfer. The expanded packet still needs 155 bytes. A compacted receiver, lost acknowledgement or a 150-byte expanded limit blocks the shortcut.

These are deliberately additive fixture sizes. The [exhaustive oracle](verify.py) checks this example, competing modes, independent issuers and failures. Production must measure serialized packets. The oracle's conclusion is limited to the supplied candidates and costs.
