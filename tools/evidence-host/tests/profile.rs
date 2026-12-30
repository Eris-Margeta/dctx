// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use dctx::OperationLimits;
use dctx::evidence::{
    Claim, Delivery, EvidenceSession, EvidenceSource, Limits, Mode, PacketRequest, Reason,
};
use dctx_evidence_host::*;

const PATH: &str = "src/lib.rs";
const SOURCE: &[u8] = "pub mod api {\r\n    pub fn café() {}\r\n}\r\n".as_bytes();
const HIDDEN: &str = "other.txt";

#[derive(Clone)]
struct Clock(Arc<AtomicU64>);

impl Clock {
    fn set(&self, now: u64) {
        self.0.store(now, Ordering::SeqCst);
    }
}

impl TrustedClock for Clock {
    fn now_ms(&self) -> Option<u64> {
        let now = self.0.load(Ordering::SeqCst);
        (now != u64::MAX).then_some(now)
    }
}

fn key(path: &str) -> InputKey {
    InputKey::parse(path).unwrap()
}

fn project() -> Project {
    Project::new("tenant-a", "project-a").unwrap()
}

fn scoped_recipient() -> Audience {
    Audience::new(project(), "reader-a", "desk-a", "review").unwrap()
}

fn manifest(project: Project, source: &[u8]) -> Manifest {
    Manifest::new(
        project,
        "revision-17",
        vec![
            ManifestEntry {
                path: key(PATH),
                object: dctx::object_key(source).unwrap(),
            },
            ManifestEntry {
                path: key(HIDDEN),
                object: dctx::object_key(b"outside the grant").unwrap(),
            },
        ],
    )
    .unwrap()
}

fn opened(project: Project) -> SealedRevision {
    SealedRevision::open(
        manifest(project, SOURCE),
        vec![
            (key(PATH), SOURCE.to_vec()),
            (key(HIDDEN), b"outside the grant".to_vec()),
        ],
    )
    .unwrap()
}

fn config(offline: bool, audit: bool) -> (Consent, Clock) {
    let scope = scoped_recipient();
    let revision = manifest(project(), SOURCE).revision().clone();
    let clock = Clock(Arc::new(AtomicU64::new(100)));
    let consent = Consent {
        audience: scope,
        revision,
        epoch: 7,
        not_before_ms: 100,
        expires_ms: 10_000,
        offline_expires_ms: offline.then_some(1_200),
        sequence_floor: 0,
        paths: BTreeSet::from([key(PATH)]),
        limits: OperationLimits::default(),
        audit_scope: audit.then(|| AuditScope::new("partition-77").unwrap()),
    };
    (consent, clock)
}

fn profile(offline: bool, audit: bool) -> (HostProfile, Audience, RevisionId, Clock) {
    let (consent, clock) = config(offline, audit);
    let scope = consent.audience.clone();
    let revision = consent.revision.clone();
    let profile = HostProfile::new(consent, opened(project()), clock.clone()).unwrap();
    (profile, scope, revision, clock)
}

fn request(path: &str) -> PacketRequest {
    let mut request = PacketRequest::new(
        "task",
        vec![Claim::Range {
            id: "body".into(),
            path: path.into(),
            start: 0,
            end: 7,
        }],
        Limits::bytes(8192),
    );
    request.source.mode = Mode::Sealed;
    request
}

fn consume(_: &[u8]) -> Result<(), ()> {
    Ok(())
}

#[test]
fn exact_manifest_rejects_bad_keys_missing_objects_and_changed_bytes() {
    for invalid in [
        "",
        "/a",
        "a/../b",
        "a//b",
        "a\\b",
        "x/.git/config",
        "x/.env",
        "a:name",
        "a. ",
    ] {
        assert_eq!(
            InputKey::parse(invalid),
            Err(HostError::Invalid),
            "{invalid}"
        );
    }
    let expected = manifest(project(), SOURCE);
    let changed = manifest(project(), b"pub fn changed() {}\n");
    assert_ne!(expected.revision(), changed.revision());
    let mismatch = SealedRevision::open(
        expected,
        vec![
            (key(PATH), b"pub fn changed() {}\n".to_vec()),
            (key(HIDDEN), b"outside the grant".to_vec()),
        ],
    );
    assert_eq!(mismatch.err(), Some(HostError::ObjectMismatch));
    assert_eq!(
        SealedRevision::open(
            manifest(project(), SOURCE),
            vec![(key(PATH), SOURCE.to_vec())]
        )
        .err(),
        Some(HostError::ObjectMismatch)
    );
    let (mut consent, clock) = config(false, false);
    consent.revision = changed.revision().clone();
    assert_eq!(
        HostProfile::new(consent, opened(project()), clock).err(),
        Some(HostError::Revision)
    );
}

#[test]
fn scope_refuses_sibling_project_principal_recipient_and_purpose() {
    let (host, audience, revision, _) = profile(false, false);
    let mut prepared = host
        .prepare(&audience, &revision, 1, &request(PATH))
        .unwrap();
    let outsiders = [
        Audience::new(
            Project::new("tenant-b", "project-a").unwrap(),
            "reader-a",
            "desk-a",
            "review",
        )
        .unwrap(),
        Audience::new(
            Project::new("tenant-a", "project-b").unwrap(),
            "reader-a",
            "desk-a",
            "review",
        )
        .unwrap(),
        Audience::new(project(), "reader-b", "desk-a", "review").unwrap(),
        Audience::new(project(), "reader-a", "desk-b", "review").unwrap(),
        Audience::new(project(), "reader-a", "desk-a", "other-purpose").unwrap(),
    ];
    for outsider in outsiders {
        assert_eq!(
            host.prepare(&outsider, &revision, 2, &request(PATH)).err(),
            Some(HostError::Scope)
        );
        assert_eq!(
            host.release::<(), ()>(
                &outsider,
                &revision,
                &mut prepared,
                None,
                |_| unreachable!()
            ),
            Err(HostError::Scope)
        );
    }
    let (another_host, _, _, _) = profile(false, false);
    assert_eq!(
        another_host.release::<(), ()>(
            &audience,
            &revision,
            &mut prepared,
            None,
            |_| unreachable!()
        ),
        Err(HostError::Scope)
    );
    assert_eq!(
        host.release(&audience, &revision, &mut prepared, None, consume),
        Ok(())
    );
    let (consent, clock) = config(false, false);
    let sibling = Project::new("tenant-a", "project-b").unwrap();
    assert_eq!(
        HostProfile::new(consent, opened(sibling), clock).err(),
        Some(HostError::Scope)
    );
}

#[test]
fn denied_and_absent_paths_are_indistinguishable() {
    let (host, audience, revision, _) = profile(false, false);
    for (number, path) in [(1, HIDDEN), (2, "unlisted.txt")] {
        assert_eq!(
            host.prepare(&audience, &revision, number, &request(path))
                .err(),
            Some(HostError::Unavailable)
        );
    }
    let mut demands = request(PATH);
    demands.source.pin = Some("wrong-pin".into());
    assert_eq!(
        host.prepare(&audience, &revision, 3, &demands).err(),
        Some(HostError::Engine(Reason::Stale))
    );
    demands.delivery = Delivery::AllowRefs;
    assert_eq!(
        host.prepare(&audience, &revision, 4, &demands).err(),
        Some(HostError::Invalid)
    );
}

#[test]
fn disconnected_deadline_and_nonrollback_clock_are_enforced_at_release() {
    let (host, audience, revision, clock) = profile(true, false);
    host.disconnect().unwrap();
    clock.set(1_100);
    let mut prepared = host
        .prepare(&audience, &revision, 1, &request(PATH))
        .unwrap();
    clock.set(1_200);
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut prepared,
            None,
            |_| unreachable!()
        ),
        Err(HostError::Unavailable)
    );
    assert_eq!(host.reconnect(6), Err(HostError::Unavailable));
    assert_eq!(
        host.prepare(&audience, &revision, 2, &request(PATH)).err(),
        Some(HostError::Unavailable)
    );
    host.reconnect(7).unwrap();
    let mut prepared = host
        .prepare(&audience, &revision, 2, &request(PATH))
        .unwrap();
    clock.set(1_199);
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut prepared,
            None,
            |_| unreachable!()
        ),
        Err(HostError::Unavailable)
    );
    clock.set(1_201);
    assert_eq!(host.reconnect(7), Err(HostError::Unavailable));
}

#[test]
fn missing_clock_and_immediate_revocation_policy_cannot_be_bypassed() {
    let (host, audience, revision, clock) = profile(false, false);
    host.disconnect().unwrap();
    assert_eq!(
        host.prepare(&audience, &revision, 1, &request(PATH)).err(),
        Some(HostError::Unavailable)
    );
    host.reconnect(7).unwrap();
    let mut prepared = host
        .prepare(&audience, &revision, 1, &request(PATH))
        .unwrap();
    clock.set(u64::MAX);
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut prepared,
            None,
            |_| unreachable!()
        ),
        Err(HostError::Unavailable)
    );
    clock.set(101);
    assert_eq!(host.reconnect(7), Err(HostError::Unavailable));
}

#[test]
fn revocation_and_request_expiry_after_pin_block_release() {
    let (host, audience, revision, clock) = profile(false, false);
    let mut request = request(PATH);
    request.limits.deadline_ms = Some(500);
    let mut expiring = host.prepare(&audience, &revision, 1, &request).unwrap();
    clock.set(600);
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut expiring,
            None,
            |_| unreachable!()
        ),
        Err(HostError::Deadline)
    );
    let mut revoked = host.prepare(&audience, &revision, 2, &request).unwrap();
    assert_eq!(host.revoke(7), Err(HostError::Sequence));
    host.revoke(8).unwrap();
    host.revoke(8).unwrap();
    assert_eq!(host.revoke(6), Err(HostError::Sequence));
    assert_eq!(host.reconnect(7), Err(HostError::Unavailable));
    assert_eq!(host.reconnect(8), Err(HostError::Unavailable));
    assert_eq!(
        host.release::<(), ()>(&audience, &revision, &mut revoked, None, |_| unreachable!()),
        Err(HostError::Unavailable)
    );
}

#[derive(Default)]
struct Ledger {
    rows: BTreeMap<(AuditScope, u64, u64), AuditSummary>,
    lose_ack: bool,
    calls: usize,
}

impl AuditWriter for Ledger {
    fn record(&mut self, summary: &AuditSummary) -> AuditRecord {
        self.calls += 1;
        let key = (
            summary.scope.clone(),
            summary.consent_epoch,
            summary.sequence,
        );
        if let Some(previous) = self.rows.get(&key) {
            return if previous == summary {
                AuditRecord::Existing
            } else {
                AuditRecord::Conflict
            };
        }
        self.rows.insert(key, summary.clone());
        if self.lose_ack {
            AuditRecord::Unavailable
        } else {
            AuditRecord::Inserted
        }
    }
}

#[test]
fn audit_loss_and_sink_failure_are_never_replayed() {
    let (host, audience, revision, _) = profile(false, true);
    let mut first = host
        .prepare(&audience, &revision, 1, &request(PATH))
        .unwrap();
    let mut ledger = Ledger {
        lose_ack: true,
        ..Ledger::default()
    };
    assert_eq!(
        host.release::<(), ()>(&audience, &revision, &mut first, None, |_| unreachable!()),
        Err(HostError::AuditUnavailable)
    );
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut first,
            Some(&mut ledger),
            |_| unreachable!()
        ),
        Err(HostError::AuditUnavailable)
    );
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut first,
            Some(&mut ledger),
            |_| unreachable!()
        ),
        Err(HostError::AuditExisting)
    );
    assert_eq!((ledger.calls, ledger.rows.len()), (2, 1));
    ledger.lose_ack = false;
    let mut second = host
        .prepare(&audience, &revision, 2, &request(PATH))
        .unwrap();
    assert_eq!(
        host.release::<(), ()>(&audience, &revision, &mut second, Some(&mut ledger), |_| {
            Err(())
        }),
        Err(HostError::Indeterminate)
    );
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut second,
            Some(&mut ledger),
            |_| unreachable!()
        ),
        Err(HostError::Consumed)
    );
    assert_eq!(
        host.prepare(&audience, &revision, 2, &request(PATH)).err(),
        Some(HostError::Sequence)
    );
    assert_eq!((ledger.calls, ledger.rows.len()), (3, 2));
    let summary = ledger.rows.values().last().unwrap();
    assert_eq!(summary.satisfied, 1);
    assert_eq!(summary.wire_bytes, summary.expanded_bytes);
    assert_eq!(summary.source_reads, 1);
}

#[test]
fn release_guard_serializes_in_flight_consumer_and_revocation() {
    let (host, audience, revision, _) = profile(false, false);
    let mut prepared = host
        .prepare(&audience, &revision, 1, &request(PATH))
        .unwrap();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (proceed_tx, proceed_rx) = mpsc::channel();
    let consumer = host.clone();
    let audience_on_thread = audience.clone();
    let revision_on_thread = revision.clone();
    let release = std::thread::spawn(move || {
        consumer.release(
            &audience_on_thread,
            &revision_on_thread,
            &mut prepared,
            None,
            |_| {
                entered_tx.send(()).unwrap();
                proceed_rx.recv().unwrap();
                Ok::<_, ()>(())
            },
        )
    });
    entered_rx.recv().unwrap();
    let revoking = host.clone();
    let (attempted_tx, attempted_rx) = mpsc::channel();
    let (revoked_tx, revoked_rx) = mpsc::channel();
    let revoke = std::thread::spawn(move || {
        attempted_tx.send(()).unwrap();
        revoking.revoke(8).unwrap();
        revoked_tx.send(()).unwrap();
    });
    attempted_rx.recv().unwrap();
    assert_eq!(revoked_rx.try_recv(), Err(mpsc::TryRecvError::Empty));
    proceed_tx.send(()).unwrap();
    release.join().unwrap().unwrap();
    revoke.join().unwrap();
    revoked_rx.recv().unwrap();
    assert_eq!(
        host.prepare(&audience, &revision, 2, &request(PATH)).err(),
        Some(HostError::Unavailable)
    );
}

struct Standalone;
impl EvidenceSource for Standalone {
    fn read(&mut self, path: &str, max_bytes: u64) -> Result<Vec<u8>, Reason> {
        assert_eq!(path, PATH);
        assert!(max_bytes >= SOURCE.len() as u64);
        Ok(SOURCE.to_vec())
    }
    fn epoch(&self) -> Result<u64, Reason> {
        Ok(7)
    }
}

#[test]
fn complete_normalized_proof_agrees_with_standalone_and_dedup_keeps_citations() {
    let (host, audience, revision, _) = profile(false, false);
    let mut sealed = request(PATH);
    sealed.claims.push(Claim::Declaration {
        id: "decl".into(),
        path: PATH.into(),
        symbol: "api::café".into(),
    });
    sealed.claims.push(Claim::Relation {
        id: "relationship".into(),
        path: PATH.into(),
        from: "api".into(),
        to: "api::café".into(),
        edge: "contains".into(),
    });
    sealed.claims.push(Claim::Range {
        id: "body2".into(),
        path: PATH.into(),
        start: 0,
        end: 7,
    });
    let mut plan = host.prepare(&audience, &revision, 1, &sealed).unwrap();
    let mut actual = host
        .release(&audience, &revision, &mut plan, None, |bytes| {
            serde_json::from_slice::<serde_json::Value>(bytes)
        })
        .unwrap();
    assert_eq!(actual["guarantee"], "sealed");
    assert!(
        actual["fragments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|fragment| fragment["citations"].as_array().unwrap().len() == 2)
    );
    let standalone = PacketRequest {
        source: dctx::evidence::SourceSelector {
            mode: Mode::Captured,
            pin: None,
        },
        ..sealed
    };
    let frame = EvidenceSession::new(Standalone)
        .packet(&standalone)
        .unwrap();
    let mut expected = serde_json::from_slice::<serde_json::Value>(&frame).unwrap();
    for key in ["guarantee", "pin"] {
        actual.as_object_mut().unwrap().remove(key);
        expected.as_object_mut().unwrap().remove(key);
    }
    assert_eq!(actual, expected);
}

#[test]
fn connectivity_change_invalidates_old_leases_and_repeated_confirmation_is_idempotent() {
    let (host, audience, revision, _) = profile(true, false);
    let mut before_disconnect = host
        .prepare(&audience, &revision, 1, &request(PATH))
        .unwrap();
    host.disconnect().unwrap();
    host.disconnect().unwrap();
    host.reconnect(7).unwrap();
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut before_disconnect,
            None,
            |_| unreachable!()
        ),
        Err(HostError::Unavailable)
    );
    let mut after_reconnect = host
        .prepare(&audience, &revision, 2, &request(PATH))
        .unwrap();
    host.reconnect(7).unwrap();
    assert_eq!(
        host.release(&audience, &revision, &mut after_reconnect, None, consume),
        Ok(())
    );
}

#[test]
fn newer_confirmation_permanently_invalidates_the_offline_grant() {
    let (host, audience, revision, clock) = profile(true, true);
    host.disconnect().unwrap();
    let request = request(PATH);
    let mut offline = host.prepare(&audience, &revision, 1, &request).unwrap();
    let mut ledger = Ledger::default();

    for epoch in [8, 7, 8] {
        assert_eq!(host.reconnect(epoch), Err(HostError::Unavailable));
    }
    host.disconnect().unwrap();
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut offline,
            Some(&mut ledger),
            |_| unreachable!()
        ),
        Err(HostError::Unavailable)
    );
    assert_eq!(
        host.prepare(&audience, &revision, 2, &request).err(),
        Some(HostError::Unavailable)
    );
    assert_eq!(ledger.calls, 0);

    // The host supplies a replacement consent and the recorded admission floor.
    let (mut consent, _) = config(true, true);
    consent.epoch = 8;
    consent.sequence_floor = 1;
    let replacement = HostProfile::new(consent, opened(project()), clock).unwrap();
    assert_eq!(
        replacement.prepare(&audience, &revision, 1, &request).err(),
        Some(HostError::Sequence)
    );
    let mut fresh = replacement
        .prepare(&audience, &revision, 2, &request)
        .unwrap();
    assert_eq!(
        replacement.release(&audience, &revision, &mut fresh, Some(&mut ledger), consume),
        Ok(())
    );
    assert_eq!(ledger.calls, 1);
    let summary = ledger.rows.values().next().unwrap();
    assert_eq!((summary.consent_epoch, summary.sequence), (8, 2));
}

#[test]
fn expiration_during_audit_is_checked_before_entering_consumer() {
    struct SlowAudit {
        clock: Clock,
        ledger: Ledger,
    }
    impl AuditWriter for SlowAudit {
        fn record(&mut self, summary: &AuditSummary) -> AuditRecord {
            self.clock.set(600);
            self.ledger.record(summary)
        }
    }
    let (host, audience, revision, clock) = profile(false, true);
    let mut request = request(PATH);
    request.limits.deadline_ms = Some(500);
    let mut prepared = host.prepare(&audience, &revision, 1, &request).unwrap();
    let mut writer = SlowAudit {
        clock,
        ledger: Ledger::default(),
    };
    assert_eq!(
        host.release::<(), ()>(
            &audience,
            &revision,
            &mut prepared,
            Some(&mut writer),
            |_| unreachable!()
        ),
        Err(HostError::Deadline)
    );
    assert_eq!(writer.ledger.rows.len(), 1);
}
