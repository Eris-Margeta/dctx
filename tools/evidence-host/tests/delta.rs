// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dctx::OperationLimits;
use dctx::evidence::{Claim, Limits, Mode, PacketRequest};
use dctx_evidence_host::*;

const A: &str = "src/a.rs";
const B: &str = "src/b.rs";
const C: &str = "src/c.rs";
const X: &str = "foreign.rs";
const INITIAL: &[(&str, &[u8])] = &[(A, b"pub fn a() {}\n"), (B, b"pub fn b() {}\n")];
const UPDATED: &[(&str, &[u8])] = &[(A, b"pub fn changed() {}\n"), (B, b"pub fn b() {}\n")];
const RENAMED: &[(&str, &[u8])] = &[(B, b"pub fn b() {}\n"), (C, b"pub fn changed() {}\n")];

#[derive(Clone)]
struct Clock {
    now: Arc<AtomicU64>,
    step: Arc<AtomicU64>,
}

impl Clock {
    fn current() -> Self {
        Self {
            now: Arc::new(AtomicU64::new(100)),
            step: Arc::new(AtomicU64::new(0)),
        }
    }

    fn advance_to(&self, now: u64) {
        self.now.store(now, Ordering::SeqCst);
    }
}

impl TrustedClock for Clock {
    fn now_ms(&self) -> Option<u64> {
        Some(
            self.now
                .fetch_add(self.step.load(Ordering::SeqCst), Ordering::SeqCst),
        )
    }
}

fn audience() -> Audience {
    Audience::new(
        Project::new("tenant", "source").unwrap(),
        "reader",
        "local",
        "inspect",
    )
    .unwrap()
}

fn root() -> RootBinding {
    RootBinding::new("source-root").unwrap()
}

fn key(path: &str) -> InputKey {
    InputKey::parse(path).unwrap()
}

fn object(bytes: &[u8]) -> String {
    dctx::object_key(bytes).unwrap()
}

fn manifest(label: &str, entries: &[(&str, &[u8])]) -> Manifest {
    Manifest::new(
        Project::new("tenant", "source").unwrap(),
        label,
        entries
            .iter()
            .map(|(path, bytes)| ManifestEntry {
                path: key(path),
                object: object(bytes),
            })
            .collect(),
    )
    .unwrap()
}

fn fresh(label: &str, entries: &[(&str, &[u8])]) -> (RevisionId, Arc<SealedRevision>) {
    let manifest = manifest(label, entries);
    let revision = manifest.revision().clone();
    let opened = SealedRevision::open(
        manifest,
        entries
            .iter()
            .map(|(path, bytes)| (key(path), bytes.to_vec()))
            .collect(),
    )
    .unwrap();
    (revision, Arc::new(opened))
}

fn opened(
    revision: &RevisionId,
    opened: Arc<SealedRevision>,
    paths: &[&str],
    clock: Clock,
) -> HostProfile {
    let grant = Consent {
        audience: audience(),
        revision: revision.clone(),
        epoch: 7,
        not_before_ms: 100,
        expires_ms: 10_000,
        offline_expires_ms: Some(1_200),
        sequence_floor: 0,
        paths: paths.iter().map(|path| key(path)).collect(),
        limits: OperationLimits::default(),
        audit_scope: None,
    };
    HostProfile::new(grant, opened, clock).unwrap()
}

fn editable(limits: DeltaLimits) -> DeltaGrant {
    DeltaGrant {
        root: root(),
        source_epoch: 17,
        sequence_floor: 40,
        editable_paths: BTreeSet::from([key(A), key(B), key(C)]),
        limits,
    }
}

fn fixture(limits: DeltaLimits) -> (HostProfile, DeltaChain, DeltaHead, Clock) {
    let (revision, snapshot) = fresh("r40", INITIAL);
    let clock = Clock::current();
    let profile = opened(&revision, snapshot, &[A, B], clock.clone());
    let chain = DeltaChain::new(&profile, &audience(), &revision, editable(limits)).unwrap();
    let head = chain.head().unwrap();
    (profile, chain, head, clock)
}

fn batch(sequence: u64, from: &RevisionId, target: Manifest, edits: Vec<DeltaEdit>) -> DeltaBatch {
    DeltaBatch {
        root: root(),
        source_epoch: 17,
        sequence,
        from: from.clone(),
        target,
        complete: true,
        edits,
    }
}

fn updated(cursor: &DeltaCursor) -> DeltaBatch {
    batch(
        41,
        cursor.revision(),
        manifest("r41", UPDATED),
        vec![replace(A, Some(INITIAL[0].1), UPDATED[0].1)],
    )
}

fn replace(path: &str, previous: Option<&[u8]>, bytes: &[u8]) -> DeltaEdit {
    DeltaEdit {
        path: key(path),
        expected: previous.map(object),
        replacement: Some(DeltaObject::Bytes {
            key: object(bytes),
            bytes: bytes.to_vec(),
        }),
        rename: None,
    }
}

fn applied(result: DeltaOutcome) -> DeltaHead {
    match result {
        DeltaOutcome::Applied(head) => head,
        _ => panic!("expected a fresh successor"),
    }
}

fn capture(profile: &HostProfile, revision: &RevisionId, sequence: u64, path: &str) -> Vec<u8> {
    let mut request = PacketRequest::new(
        "q1",
        vec![Claim::Range {
            id: "file".into(),
            path: path.into(),
            start: 0,
            end: 9,
        }],
        Limits::bytes(8192),
    );
    request.source.mode = Mode::Sealed;
    let mut prepared = profile
        .prepare(&audience(), revision, sequence, &request)
        .unwrap();
    profile
        .release(&audience(), revision, &mut prepared, None, |frame| {
            Ok::<_, ()>(frame.to_vec())
        })
        .unwrap()
}

fn compare_fresh(
    head: &DeltaHead,
    label: &str,
    entries: &[(&str, &[u8])],
    path: &str,
    clock: &Clock,
) -> Vec<u8> {
    let paths: Vec<_> = entries.iter().map(|(path, _)| *path).collect();
    let (expected, snapshot) = fresh(label, entries);
    assert_eq!(head.cursor.revision(), &expected);
    let replayed = opened(&expected, Arc::clone(&head.revision), &paths, clock.clone());
    let rebuilt = opened(&expected, snapshot, &paths, clock.clone());
    let packet = capture(&replayed, &expected, 1, path);
    assert_eq!(packet, capture(&rebuilt, &expected, 1, path));
    packet
}

#[test]
fn replace_rename_and_tombstone_match_independent_rebuild_and_preserve_historical_pins() {
    let (profile, chain, original, clock) = fixture(DeltaLimits::default());
    let before = capture(&profile, original.cursor.revision(), 1, A);
    assert_eq!(original.cursor.source_epoch(), 17);
    let changed = applied(
        chain
            .apply(&original.cursor, updated(&original.cursor))
            .unwrap(),
    );
    assert_eq!(changed.cursor.sequence(), 41);
    let after = compare_fresh(&changed, "r41", UPDATED, A, &clock);
    assert_ne!(before, after);
    match chain
        .apply(&original.cursor, updated(&original.cursor))
        .unwrap()
    {
        DeltaOutcome::Duplicate(cursor) => assert_eq!(cursor.revision(), changed.cursor.revision()),
        _ => panic!("lost acknowledgement must not apply twice"),
    }
    let moved = applied(
        chain
            .apply(
                &changed.cursor,
                batch(
                    42,
                    changed.cursor.revision(),
                    manifest("r42", RENAMED),
                    vec![
                        DeltaEdit {
                            path: key(A),
                            expected: Some(object(UPDATED[0].1)),
                            replacement: None,
                            rename: Some("rename-1".into()),
                        },
                        DeltaEdit {
                            path: key(C),
                            expected: None,
                            replacement: Some(DeltaObject::Moved {
                                key: object(UPDATED[0].1),
                            }),
                            rename: Some("rename-1".into()),
                        },
                    ],
                ),
            )
            .unwrap(),
    );
    compare_fresh(&moved, "r42", RENAMED, C, &clock);
    let remaining = &RENAMED[..1];
    let deleted = applied(
        chain
            .apply(
                &moved.cursor,
                batch(
                    43,
                    moved.cursor.revision(),
                    manifest("r43", remaining),
                    vec![DeltaEdit {
                        path: key(C),
                        expected: Some(object(RENAMED[1].1)),
                        replacement: None,
                        rename: None,
                    }],
                ),
            )
            .unwrap(),
    );
    compare_fresh(&deleted, "r43", remaining, B, &clock);
    assert_eq!(before, capture(&profile, original.cursor.revision(), 2, A));
    assert_eq!(after, compare_fresh(&changed, "r41", UPDATED, A, &clock));
}

#[test]
fn gap_requires_authoritative_repin_and_never_promotes_candidate() {
    let (_, chain, original, clock) = fixture(DeltaLimits::default());
    let mut missing = updated(&original.cursor);
    missing.sequence = 42;
    assert_eq!(
        chain.apply(&original.cursor, missing).err(),
        Some(DeltaError::Gap)
    );
    assert_eq!(chain.head().err(), Some(DeltaError::NeedsRebuild));
    assert_eq!(
        chain
            .apply(&original.cursor, updated(&original.cursor))
            .err(),
        Some(DeltaError::NeedsRebuild)
    );
    compare_fresh(&original, "r40", INITIAL, A, &clock);
    let (recovered, snapshot) = fresh("r42", UPDATED);
    let profile = opened(&recovered, snapshot, &[A, B], clock);
    let recovery = DeltaChain::new(
        &profile,
        &audience(),
        &recovered,
        DeltaGrant {
            source_epoch: 18,
            sequence_floor: 42,
            ..editable(DeltaLimits::default())
        },
    )
    .unwrap();
    assert_eq!(recovery.head().unwrap().cursor.revision(), &recovered);
}

#[test]
fn wrong_precondition_incomplete_membership_and_unlinked_rename_do_not_publish() {
    for variant in 0..4 {
        let (_, chain, original, clock) = fixture(DeltaLimits::default());
        let mut bad = updated(&original.cursor);
        match variant {
            0 => bad.edits[0].expected = None,
            1 => bad.complete = false,
            2 => bad.target = manifest("r41", &[(A, UPDATED[0].1), (C, INITIAL[1].1)]),
            3 => {
                bad.edits[0].replacement = Some(DeltaObject::Moved {
                    key: object(UPDATED[0].1),
                })
            }
            _ => unreachable!(),
        }
        assert_eq!(
            chain.apply(&original.cursor, bad).err(),
            Some(DeltaError::InvalidBatch)
        );
        assert_eq!(chain.head().err(), Some(DeltaError::NeedsRebuild));
        compare_fresh(&original, "r40", INITIAL, B, &clock);
    }
}

#[test]
fn changed_duplicate_conflicts_and_unproven_old_history_fails_closed() {
    let (_, chain, original, _) = fixture(DeltaLimits::default());
    let changed = applied(
        chain
            .apply(&original.cursor, updated(&original.cursor))
            .unwrap(),
    );
    let alternates: &[(&str, &[u8])] = &[(A, b"pub fn conflicting() {}"), INITIAL[1]];
    let conflict = batch(
        41,
        original.cursor.revision(),
        manifest("r41-alt", alternates),
        vec![replace(A, Some(INITIAL[0].1), alternates[0].1)],
    );
    assert_eq!(
        chain.apply(&changed.cursor, conflict).err(),
        Some(DeltaError::Conflict)
    );
    assert_eq!(chain.head().err(), Some(DeltaError::NeedsRebuild));
    let (_, chain, original, _) = fixture(DeltaLimits::default());
    let mut head = applied(
        chain
            .apply(&original.cursor, updated(&original.cursor))
            .unwrap(),
    );
    for sequence in 42..=57 {
        let next = batch(
            sequence,
            head.cursor.revision(),
            manifest(&format!("r{sequence}"), UPDATED),
            vec![],
        );
        head = applied(chain.apply(&head.cursor, next).unwrap());
    }
    assert_eq!(
        chain
            .apply(&original.cursor, updated(&original.cursor))
            .err(),
        Some(DeltaError::Conflict)
    );
}

#[test]
fn stale_or_foreign_cursor_cannot_advance_current_chain() {
    let (_, chain, first, _) = fixture(DeltaLimits::default());
    let (_, other, foreign, _) = fixture(DeltaLimits::default());
    assert_eq!(
        chain.apply(&foreign.cursor, updated(&first.cursor)).err(),
        Some(DeltaError::StaleCursor)
    );
    assert_eq!(other.head().unwrap().cursor.sequence(), 40);
    let advanced = applied(chain.apply(&first.cursor, updated(&first.cursor)).unwrap());
    let next = || {
        batch(
            42,
            advanced.cursor.revision(),
            manifest("r42", UPDATED),
            vec![],
        )
    };
    assert_eq!(
        chain.apply(&first.cursor, next()).err(),
        Some(DeltaError::StaleCursor)
    );
    assert_eq!(
        applied(chain.apply(&advanced.cursor, next()).unwrap())
            .cursor
            .sequence(),
        42
    );
}

#[test]
fn bounded_work_foreign_roots_and_unapproved_edits_preserve_current_cursor() {
    let limit = DeltaLimits {
        new_bytes: 10,
        manifest_entries: 2,
        ..DeltaLimits::default()
    };
    let (_, chain, original, _) = fixture(limit);
    assert_eq!(
        chain
            .apply(&original.cursor, updated(&original.cursor))
            .err(),
        Some(DeltaError::Limit)
    );
    let insert = &[(A, INITIAL[0].1), (B, INITIAL[1].1), (C, b"x")];
    let extras = batch(
        41,
        original.cursor.revision(),
        manifest("r41", insert),
        vec![replace(C, None, b"x")],
    );
    assert_eq!(
        chain.apply(&original.cursor, extras).err(),
        Some(DeltaError::Limit)
    );
    let mut foreign = updated(&original.cursor);
    foreign.root = RootBinding::new("sibling-root").unwrap();
    assert_eq!(
        chain.apply(&original.cursor, foreign).err(),
        Some(DeltaError::Scope)
    );
    let mut foreign = updated(&original.cursor);
    foreign.edits[0].path = key(X);
    foreign.edits[0].replacement = Some(DeltaObject::Bytes {
        key: object(b"x"),
        bytes: b"x".to_vec(),
    });
    assert_eq!(
        chain.apply(&original.cursor, foreign).err(),
        Some(DeltaError::Scope)
    );
    assert_eq!(chain.head().unwrap().cursor.sequence(), 40);
    let next = batch(
        41,
        original.cursor.revision(),
        manifest("r41", INITIAL),
        vec![],
    );
    assert_eq!(
        applied(chain.apply(&original.cursor, next).unwrap())
            .cursor
            .sequence(),
        41
    );
}

#[test]
fn source_epoch_reset_explicit_loss_and_revocation_block_replay() {
    let (_, chain, head, _) = fixture(DeltaLimits::default());
    let mut older = updated(&head.cursor);
    older.source_epoch = 16;
    assert_eq!(
        chain.apply(&head.cursor, older).err(),
        Some(DeltaError::SourceEpoch)
    );
    let mut reset = updated(&head.cursor);
    reset.source_epoch = 18;
    assert_eq!(
        chain.apply(&head.cursor, reset).err(),
        Some(DeltaError::NeedsRebuild)
    );
    assert_eq!(chain.head().err(), Some(DeltaError::NeedsRebuild));
    let (_, chain, head, _) = fixture(DeltaLimits::default());
    chain.mark_lost().unwrap();
    assert_eq!(
        chain.apply(&head.cursor, updated(&head.cursor)).err(),
        Some(DeltaError::NeedsRebuild)
    );
    let (profile, chain, head, clock) = fixture(DeltaLimits::default());
    profile.disconnect().unwrap();
    assert_eq!(
        chain.apply(&head.cursor, updated(&head.cursor)).err(),
        Some(DeltaError::Host(HostError::Unavailable))
    );
    assert!(!capture(&profile, head.cursor.revision(), 1, A).is_empty());
    clock.advance_to(1_200);
    assert_eq!(
        chain.head().err(),
        Some(DeltaError::Host(HostError::Unavailable))
    );
    profile.reconnect(7).unwrap();
    assert_eq!(chain.head().unwrap().cursor.sequence(), 40);
    profile.revoke(8).unwrap();
    assert_eq!(
        chain.apply(&head.cursor, updated(&head.cursor)).err(),
        Some(DeltaError::Host(HostError::Unavailable))
    );
}

#[test]
fn starting_with_partial_manifest_visibility_is_refused() {
    let (revision, snapshot) = fresh("r40", INITIAL);
    let narrower = opened(&revision, snapshot, &[A], Clock::current());
    assert_eq!(
        DeltaChain::new(
            &narrower,
            &audience(),
            &revision,
            editable(DeltaLimits::default())
        )
        .err(),
        Some(DeltaError::Scope)
    );
}

#[test]
fn changed_declaration_rebinds_and_old_lookup_remains_historical() {
    let (old_profile, chain, original, clock) = fixture(DeltaLimits::default());
    let updated = applied(
        chain
            .apply(&original.cursor, updated(&original.cursor))
            .unwrap(),
    );
    let (fresh_id, fresh_snapshot) = fresh("r41", UPDATED);
    let replayed = opened(
        updated.cursor.revision(),
        updated.revision,
        &[A, B],
        clock.clone(),
    );
    let rebuilt = opened(&fresh_id, fresh_snapshot, &[A, B], clock);
    let declaration = |symbol: &str| {
        let mut req = PacketRequest::new(
            "q1",
            vec![Claim::Declaration {
                id: "decl".into(),
                path: A.into(),
                symbol: symbol.into(),
            }],
            Limits::bytes(8192),
        );
        req.source.mode = Mode::Sealed;
        req
    };
    assert!(
        old_profile
            .prepare(
                &audience(),
                original.cursor.revision(),
                1,
                &declaration("a")
            )
            .is_ok()
    );
    assert_eq!(
        replayed
            .prepare(&audience(), updated.cursor.revision(), 1, &declaration("a"))
            .err(),
        Some(HostError::Engine(dctx::evidence::Reason::Unknown))
    );
    let answer = |profile: &HostProfile| {
        let mut prepared = profile
            .prepare(&audience(), &fresh_id, 2, &declaration("changed"))
            .unwrap();
        profile
            .release(&audience(), &fresh_id, &mut prepared, None, |frame| {
                Ok::<_, ()>(frame.to_vec())
            })
            .unwrap()
    };
    assert_eq!(answer(&replayed), answer(&rebuilt));
}

#[test]
fn deadline_during_object_verification_preserves_atomic_cursor_and_can_retry() {
    let (_, chain, original, clock) = fixture(DeltaLimits::default());
    let bytes = vec![b'x'; 4 << 20];
    let target: &[(&str, &[u8])] = &[(A, &bytes), INITIAL[1]];
    let next = || {
        batch(
            41,
            original.cursor.revision(),
            manifest("r41", target),
            vec![replace(A, Some(INITIAL[0].1), &bytes)],
        )
    };
    clock.step.store(45, Ordering::SeqCst);
    assert_eq!(
        chain.apply(&original.cursor, next()).err(),
        Some(DeltaError::Host(HostError::Deadline))
    );
    clock.step.store(0, Ordering::SeqCst);
    assert_eq!(chain.head().unwrap().cursor.sequence(), 40);
    let applied = applied(chain.apply(&original.cursor, next()).unwrap());
    assert_eq!(applied.cursor.sequence(), 41);
    assert_eq!(
        applied.cursor.revision(),
        manifest("r41", target).revision()
    );
}
