<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Evidence packets for dctx

**Target contract, revision 1.** See the [source guide](../../EVIDENCE.md) for the subset implemented in this checkout. The design includes capabilities and performance gates beyond the current executable. Version 1 of this proposal is independent of the product version. Existing [named context](../../CONTEXT.md), [RPC](../../protocol/README.md), pack, map and desktop behavior stay intact.

Start with a question that can be checked. For example, “Does this public entry point still call the old writer?” A ranked snippet can show the old writer. To establish the call, the reader also needs the right caller, the call site, a binding to the right declaration under the chosen build settings and evidence that none of the relevant names were hidden. If two writers match, return the ambiguity. If an editor adds a second writer, invalidate the old unique binding even if the caller's bytes never change.

The proposed engine accepts an explicit list of claims. It returns a small packet of authorized, cited evidence or a precise reason it cannot do so. The developer can inspect what was omitted, ask a narrower question, or read the original range. A host may act on the result only under its own rules. Source text cannot issue commands. No model, remote service, vector store, daemon, Git executable or orchestration system is required.

## Reading and implementation order

| Question | Contract |
|---|---|
| Which bytes and permissions are we talking about? | [Views, incremental work and storage](VIEWS.md) |
| What proves a claim and what should cross the wire? | [Evidence and packet selection](PLANNING.md) |
| What can a library or CLI caller rely on? | [Public API, transport and receipts](PROTOCOL.md) |
| How can an external scheduler use the same engine? | [Optional host adapter](ADAPTER.md) |
| What must pass before changing any default? | [Implementation and acceptance](ACCEPTANCE.md) |
| What can be checked now? | [Fixture data](vectors.json) and [offline reference checks](verify.py) |
| How much does a verifiable answer cost on the wire? | [Complete single-range response](range-ready.json) |

Run `python3 docs/design/evidence-v1/verify.py` from the checkout. It checks the proposal against synthetic data only. It never opens a project for indexing, runs dctx, or contacts a provider.

**First implementation cut.** Support one local file range from explicit input through a verified answer and refusal. The [example request](PROTOCOL.md) selects 14 source bytes. Its complete JSON response takes 1,145 bytes. Send only the cited 29-byte payload to a reader that needs the source, keeping the proof with a trusted host when policy permits. For a human who knows the location, a direct read can be cheaper. Measure that comparison before building a cache.

## Source audit

Public `main` and remote HEAD were both `ddb18fe578bfdaebc02adb5a8e1af5edaa480f19` at inspection. `VERSION` reads `1.3.2`. The tag `v1.3.2` is `a3b1765872e577ed4678ce1e5ff77149187697aa`, 171 commits behind this checkout by `git describe`. Pin the full source revision, lockfile, toolchain, build features and executable digest for comparisons. This is a source review. No claims below depend on a locally installed binary.

| Existing path at that revision | Keep | Gap this proposal closes |
|---|---|---|
| [CLI context](../../../crates/dctx-cli/src/context_cmd.rs) and [named selection](../../../crates/dctx/src/context/named.rs) | One snapshot per batch, file or ID resolution, verified source first, bounded neighbor explanations | First ranked match, up to 40 lines and four neighbors are useful for discovery. A name collision, truncated body or missing dependency must be visible to a proof consumer. |
| [Task selection](../../../crates/dctx/src/context/mod.rs) and [JSON rendering](../../../crates/dctx/src/context/pack_json.rs) | Task terms, find, neighbors and reads | Do not derive required claims by parsing tabular search output. Charge the final encoded payload and envelope explicitly. |
| [Chunk identity and sessions](../../../crates/dctx/src/context/chunks.rs) | Role, target and content identity, full-size selection before optional references, reset, bounded memory | A successful page adds to history before the recipient confirms retention. History lasts one CLI invocation or RPC connection. It cannot certify context after compaction. |
| [Reuse entry](../../../crates/dctx/src/session/reuse/entry.rs), [inventory check](../../../crates/dctx/src/session/reuse/verify.rs) and [warm decode](../../../crates/dctx/src/session/reuse/warm.rs) | Isolated roots, digest checks, refreshed equal-content stamps and leases | Reuse compares an inventory and retained generation. A miss can fall through to `snapshot_inner`. Equal trusted stamps can avoid reading bytes. The feature-gated thread-local decoded object holds one generation up to 4 MiB and 50,000 rows. It cannot avoid full validation work in a new process. |
| [Facade graph](../../../crates/dctx/src/index/mod.rs) and [linker](../../../crates/dctx/src/index/refs.rs) | Structural nodes, lookup indexes, call and import links and confidence | The October [spec](../../SPEC.md) §7 predates these links. Current `IndexedEdge` stores two generation-local indexes, kind and confidence. Call links alone cannot stand in for proof of binding or exhaustive impact. |
| [Crate map](../../CRATE-MAP.md), [cache adapter](../../../crates/dctx-adapter-cache/src/lib.rs) and [model](../../formal/dctx-cache/README.md) | Engine-owned rendering, explicit ports, leases, bounded GC and modeled failure interleavings | The CLI uses the facade path. The existence of `dctx-map-query::Index` and a separate store does not establish that the CLI runs them. Qualify or adapt one implementation behind the facade. |

Preserve [Identity v1](../contracts/IDENTITY-v1.md), [Cache v1](../contracts/CACHE-v1.md), [Segments v1](../contracts/SEGMENTS-v1.md), [API ports](../contracts/API-PORTS-v1.md) and [DTS](../contracts/DTS-v2.md) at their existing boundaries. The new evidence operation makes the incremental, coverage, policy and budgeting requirements of [SPEC](../../SPEC.md) §§5–13, 17–21 and 31 concrete. No silent reinterpretation of a v1 ID, freshness label, flag, ledger, golden byte or error code is permitted. If a capability cannot be met, decline that operation.

## What the measurements actually support

- The [warm comparison](../../results/DCX-WARM-02.md) measured fresh processes reusing a retained index with zero rebuild and verification reads. Checkout p50 was 94.43 ms, above the 50 ms gate. A synthetic 4,000-file tree hit 31.63 ms. File count alone is a poor routing rule. The [Linux fixture](../../benchmark/map-latency.md) also shows p50 improving while p95 got worse.
- The [November session study](../../BENCHMARK-20261111.md) used a private workspace, 20 questions and three repeats per arm. Median strict citation recall and list-price USD per question were 19.34% and 0.179670 for grep plus reads, 13.41% and 0.176401 for warm CLI, 70.91% and 0.195418 for a harness prefix plus reads. The prefix improved recall and cost 8.8% more, missing the 15% savings goal. It was an experiment with a different build and harness. The private answers cannot serve as a reproducible release gate.
- The first implementation should therefore compare direct verified reads, current ranked context and an explicit packet on the same small public cases before optimizing a large persistent index. Keep direct reads when they win. A hundred-page cache saving one read can be a net loss.
