<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Holy Trinity Testing for evidence

The [official Holy Trinity Testing CLI](https://github.com/Eris-Margeta/holy-trinity-testing/tree/1cbb903e994a0270ff1692e81ae54a35c1005b30/packages/cli)
checks [expected.tsv](expected.tsv) against the source revisions in the model
headers. Each positive model has a deliberately broken control. A missing
tool, unexpected result, stale model header or failed Rust replay fails the run.

The [development dependency manifest](../../../tools/testing-dependencies.json)
pins `holy-trinity` 0.1.2 (MIT) from the upstream project. The runner checks
the Git revision and package metadata and exports only files from that revision.
The installed dctx binary has no dependency on the verification toolchain.
Update the manifest, rerun preparation in a clean checkout and review each
control before adopting a new tool revision.

| Tool | Question | Scope |
|---|---|---|
| [TLA+ and TLC](EvidenceLifecycle.tla) | Can event order, revocation or a crash invalidate an accepted promise? | Two roots, bounded generations, one reader, one writer and its competitor. Thirteen counterexamples. |
| [Lean 4](lean/Delivery.lean) | Does reference admission require current proof? | Pure rules for delivery, reset, [accounting](lean/Accounting.lean), underflow and receipt replay. Two false propositions must fail. |
| [Bend 2](bend2/README.md) | Does Rust agree on concrete boundary cases? | Six laws, one broken reset rule, and a generated table of 24 cases [replayed in Rust](../../../crates/dctx/tests/bend2_predictions.rs). |

Use the repository Rust toolchain, Git, Bash, Python 3, curl, shasum, Java 17, Lean
4.22.0 and Bun 1.5.0 on PATH. The [CI job](../../../.github/workflows/holy-trinity.yml)
shows the Linux setup. Use a full clone for the Git ancestry check. Run from
the repository root with a working Rust dependency cache.

```sh
just trinity-prepare
cargo test --locked --no-run -p dctx --lib
cargo test --locked --no-run -p dctx --test bend2_predictions
cargo test --locked --no-run -p dctx --test evidence_delivery
cargo test --locked --no-run -p dctx-cli --test evidence
cargo test --locked --no-run -p dctx-cli --test managed_evidence
just trinity
```

The preparation step fetches pinned CLI and Bend sources and a digest-checked
TLC jar into `target/`. The [runner](../../../scripts/holy-trinity.sh) exports
only the pinned sources, disables Bend telemetry and runs Cargo offline.
The same scripts work without just via `bash scripts/holy-trinity.sh --prepare`
and `bash scripts/holy-trinity.sh`. A complete run reports **21 as expected,
0 failed, 0 skipped**, five Rust replays, paired controls and current headers.
The same command then runs the [cache lifecycle model](../dctx-cache/README.md)
with the verified TLC jar. All three configurations must pass, and all nine
mutations or reachability checks must exhibit the expected counterexample.
Finally, the managed-cache CLI tests exercise actual quota, expiry, locking,
publication, corruption and scoped-purge behavior. Missing cases fail the gate.

When a counterexample appears, preserve the trace locally and reproduce it
against the corresponding Rust boundary. Add a regression test, fix the
implementation or model, then retain a negative control. Review the model
against the resulting implementation commit before changing its `MODELS`
header. Never regenerate expected outputs simply to make the check pass.
These checks cover named rules and bounded schedules. They provide no
certification or proof of the entire application.

## Evidence lifecycle model

This finite TLA+ model exercises the failure interleavings in the [evidence
acceptance plan](../../design/evidence-v1/ACCEPTANCE.md#b2-mandatory-failure-matrix)
alongside the [cache lifecycle model](../dctx-cache/README.md).

Two roots start with separate immutable generation zero objects. A bounded
writer on the first root reserves one storage unit and stages one new generation against base
zero. A competing publication can advance either root. Losing an input change
or observing a stale base prevents the reserved writer from publishing. A crash
can happen after reserve or stage. Recovery drops the writer's reservation and
keeps committed heads. Publication swaps the head and its cursor together.
One reader may retain a lease while the head moves. Reclamation uses the exact
root and generation and waits until its lease is gone.

One receipt for the first root binds its generation and epoch. One reset may advance its epoch,
and one revocation may remove access to either root. A timeout is a logical
expiry event. An offer is pending until acknowledged, and independent
verification must follow acknowledgement before a reference qualifies. Reset,
revocation, expiry and head changes make stale facts unusable immediately.
Cleanup removes their obsolete records separately.

## Checks and counterexamples

| Property | Intent | Failing transition |
|---|---|---|
| `ImmutableVisibility` | Every committed head has a complete immutable generation. | Pointer published before stage |
| `LiveLeaseProtected` | Reclamation preserves the exact leased generation. | Reclaim ignores lease |
| `NoOverspend` | Stored bytes plus the reserved writer's footprint fit four abstract units. | Start omits reservation |
| `CursorPinAtomic` | Recovery cursor and published head advance together. | Publish updates head alone |
| `FreshPublication` | A writer cannot commit across a competing publication or a lost change. | Publish ignores current base or missing change |
| `NoUseAfterRevocation` | Release checks current authority for both full content and references. | Use ignores revocation |
| `ReferenceHasProof` | Reference requires acceptance and independent proof within its bound root, view, epoch and lifetime. | Use accepts ACK alone, foreign root, old view, previous epoch or expired receipt |
| `EventuallyClean` | Once eligible, invalid writers, obsolete receipts and collectible objects are eventually cleared. | Recovery remains disabled |

TLC checks the base configuration under weak fairness of writer recovery,
obsolete-receipt cleanup and per-generation reclamation. It may postpone those
actions while their guards are disabled. Once an old object is collectible, a
reader can no longer acquire it through the current head. Fairness does not
require a writer, reader release, revocation, expiry, reset or receipt to
occur. The checker timeout is a separate execution bound.

## Run

From the repository root with Java 17+, Bash and Python 3:

```sh
sh docs/formal/dctx-evidence/check.sh
```

Set `DCTX_EVIDENCE_JAVA` to an absolute Java executable path when the default
Java is older. The check uses the [shared TLC launcher](../dctx-cache/tlc.sh),
one worker and a 512 MiB Java heap. It resolves the tool into
`target/dctx-tla2tools.jar` through the launcher's existing rules. A usable jar
can be placed there for disconnected runs. Logs and counterexamples stay in the
printed `target/dctx-evidence-tlc.*` directory. A timeout, parse error or
different counterexample fails the check. `TLC_TIMEOUT` defaults to 90 seconds
per configuration.

## Verified run

TLC 2.19 (revision `5a47802`, TLA+ tools 1.7.4) under OpenJDK 17.0.21
completed the base check with 148,500 generated states, 20,250 distinct states
and a search depth of 15. All 13 deliberate mutations produced counterexamples
for their named properties. The recovery mutant produced a temporal
counterexample with a stuttering suffix.

The local tool jar used for this run had SHA-256
`936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88`.

## Scope

Generations abstract complete immutable bytes. Sizes are integer slots and the
receipt holds one implicit payload. Root and generation labels abstract
project, identity and evidence binding. The model covers abstract commit,
recovery, invalidation and reclamation. Concrete filesystem durability,
storage quotas and multiple concurrent or repeated offers require the fault
injection and integration gates in the acceptance plan. Keep those gates for
any implementation that relies on these checks.
