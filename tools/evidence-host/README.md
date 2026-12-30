<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Optional sealed evidence host

`dctx-evidence-host` is a local Rust library in a separate workspace. It uses the public `dctx::evidence` API with `evidence` and `syntax-rust` enabled. The ordinary facade and CLI have no dependency on this package. The package implements a narrow [orchestration profile](../../docs/design/evidence-v1/ADAPTER.md) over immutable in-memory inputs and a synchronous trusted consumer.

## Use the profile

1. Authenticate a tenant, project, principal, recipient and purpose in the surrounding host. Construct an `Audience` from the authenticated values. Open the trusted ordered membership as a `Manifest`. Bind the resulting `RevisionId` in the outstanding task and in the process grant.
2. Open `SealedRevision` from that manifest and the exact objects. Object keys and lengths are verified with `dctx::object_key`. File keys are validated before any read. The store holds at most 4,096 entries, 64 MiB total object bytes, and 8 MiB per object. A grant names its visible files explicitly.
3. Create `HostProfile` with the already issued `Consent`, the verified revision and a `TrustedClock`. `sequence_floor` must reflect the host ledger's latest reserved attempt for this scope. The profile admits strictly increasing sequences and up to 16 live attempts. The host decides whether the current task needs evidence at all.
4. Construct a `PacketRequest` with `Mode::Sealed` and `Delivery::Full`. Give `prepare` the exact authenticated audience and revision from the task. The result is opaque and single-use. The profile validates the ready frame, scoped pin, required claim set, issuer, authorized object and span, payload bytes, citations and hard byte ceilings. File-local Rust declarations and containment are independently extracted again with the same qualified parser. The additional validation counts toward the request's time window.
5. Pass the prepared value to `release` for the same audience and revision. Supply a bounded synchronous local consumer. When the grant requires audit, supply an `AuditWriter` that atomically inserts by `(scope, consent_epoch, sequence)`. Authority and lease checks run before audit and immediately before the consumer. Revocation serializes with the consumer. Both callbacks run under the guard and must avoid re-entering the profile.

Every `prepare` starts an ephemeral evidence session. The source remains in host process memory for the lifetime of the profile, and prepared frames are discarded when their leases expire or are invalidated. The profile refuses cross-project and cross-tenant access, even when two manifests contain byte-identical objects. Denied paths and absent paths share an unavailable result. A packet carries its evidence to the authorized recipient only. General telemetry may use the approved audit summary, which contains no paths, raw claims, source bytes or global object hashes.

## Revocation, disconnection and audit

The host supplies a non-rollback clock in the same time domain as the grant, including continuity across process restarts. An absent clock sample or rollback invalidates this profile's leases. `disconnect` invalidates outstanding attempts. New offline work requires an explicitly pre-authorized time window, which is an absolute cutoff. A grant that requires immediate revocation leaves `offline_expires_ms` unset. `reconnect` requires a fresh authenticated confirmation. A stale epoch suspends access and a newer epoch permanently invalidates the grant. `revoke` advances the consent epoch, invalidates outstanding attempts and clears their retained frames. A new consent grant requires a new profile.

An audit record records release intent before the consumer runs. An existing intent or an unavailable writer blocks release. A consumer failure returns `Indeterminate`, and the profile consumes the packet before entering the consumer so that this attempt cannot forward twice. The surrounding host reconciles indeterminate outcomes by its durable attempt identity. Durable sequence allocation, audit persistence, revocation feed, external authorization and any subsequent action belong to the host. A historical answer must be checked against current state before the host acts on it.

This profile covers complete local range, Rust declaration and file-local `contains` evidence in the current v1 full-frame contract. It has no provider dependencies, sockets, ambient filesystem access, credential handling, background tasks or deployment steps. Receiver residency, reference transport, billing, remote operations and retention outside the profile are separate capabilities.

## Replay an authenticated immutable source journal

Use `DeltaChain` when the trusted source supplies complete, ordered changes for one opened root. Its originating host must have complete visibility into the opened manifest. Supply a separate `DeltaGrant` that names the root binding, source epoch, accepted starting sequence, exact editable paths and work ceilings. Editable paths can include explicitly authorized future insertions.

Each `DeltaBatch` advances exactly one journal sequence. It carries the exact parent `RevisionId`, independently attested target `Manifest`, a completeness assertion and edits sorted by path. Every edit states the expected prior object or prior absence. A rename links one tombstone and one insertion under the same batch-local name. That pure move shares the source object bytes. A move with content changes can be represented as a tombstone and an independently verified insert. No working tree fallback is involved.

`apply` verifies changed objects and recomputes the target's complete flat manifest identity before publishing the successor and cursor together. The returned `DeltaHead` is an immutable source input. Use a separately issued `Consent` bound to its exact revision to open a new evidence profile. Historical revisions continue to answer their own predicates within their original grants. A cursor can only advance its originating chain. It stays in memory with its chain.

A recognized duplicate of one of the last 16 batches returns the current committed cursor. A sequence gap, a conflicting or unverifiable duplicate, reported loss, newer source epoch or invalid authoritative membership requires a fresh sealed pin. A locally oversized batch leaves the prior prefix intact. The durable source owner decides how to recover sequence and epoch across restart. Neither the cursor nor an accepted prefix asserts the latest upstream head.

Replay and current-prefix access require online consent. Disconnection and revocation interrupt staged validation and close publication. An already authorized historical profile may use its own offline window. Every operation caps changed paths at 256 and newly supplied bytes at 16 MiB, with caller-configured tighter limits. Flat manifest validation takes work proportional to the bounded manifest size, up to 4,096 entries. Unchanged bytes and pure moves share immutable buffers. The host accounts for historical pins it retains. This profile provides memory-only publication and has no tree-v1 identity, disk recovery or large-root performance qualification.

## Run the offline suite

Run this command from the repository root.

```sh
CARGO_TARGET_DIR="$PWD/target/host-check" CARGO_INCREMENTAL=0 \
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2 \
  cargo test --offline --locked --manifest-path tools/evidence-host/Cargo.toml
```

The tests compare normalized hosted and standalone proofs and compare replayed sealed packets byte for byte with fresh rebuilds. Fault cases cover foreign scopes, changed inputs, stale pins, failed byte verification, expired and non-monotonic clocks, lost audit acknowledgements, failed consumers and revocation before or during release. Qualify against the pinned engine and parser again when updating either dependency. Frame schema or identity changes fail verification until the profile is updated.

### Local process boundary fixture

`tests/process_boundary.rs` opens independent manifest and object copies in
separate child processes. A test controller uses anonymous pipes and bounded
ASCII frames. The fixture checks stale revision and foreign audience refusal,
lease invalidation after disconnect and revocation, and audit intent before a
local effect. It closes the pipe after an effect without acknowledging the
result, then opens the same revision from a third manifest copy. A replay with
a stale sequence floor is refused against the existing audit intent. A
reopened profile with the recorded floor rejects that sequence at admission.

Run just this fixture with the command above and add `--test process_boundary`.
The clock, caller identity, revision descriptors and sequence floors are
fixture inputs. The local exclusive files stand in for host-owned audit and
effect boundaries. This fixture exercises process loss and replay after a
completed file write. Crash consistency, partial audit writes, durable external
sequence allocation, remote authentication and networking require separate
qualification.
