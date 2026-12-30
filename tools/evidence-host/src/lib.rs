// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Optional local profile for authorized, immutable dctx evidence.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod authority;
mod delta;
mod input;
mod verify;

use std::fmt;
use std::sync::Arc;

use dctx::evidence::{Delivery, EvidenceSession, Mode, PacketRequest, Reason};

pub use authority::{Consent, TrustedClock};
use authority::{Inner, Permit, Source};
pub use delta::{
    DeltaBatch, DeltaChain, DeltaCursor, DeltaEdit, DeltaError, DeltaGrant, DeltaHead, DeltaLimits,
    DeltaObject, DeltaOutcome, RootBinding,
};
pub use input::{Audience, InputKey, Manifest, ManifestEntry, Project, RevisionId, SealedRevision};

/// Refusal from the scoped host profile. No path, source text or target details are attached.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum HostError {
    /// A key, consent record or host request is malformed.
    Invalid,
    /// The tenant, project, principal, recipient, purpose or profile instance is different.
    Scope,
    /// The supplied revision is outside the authorized exact manifest.
    Revision,
    /// The manifest and the opened immutable objects differ.
    ObjectMismatch,
    /// Authority or trusted time is unavailable, expired, disconnected or revoked.
    Unavailable,
    /// The request's bounded release window has ended.
    Deadline,
    /// The supplied epoch or attempt sequence is stale or already registered.
    Sequence,
    /// An input, memory or outstanding-attempt ceiling was reached.
    Limit,
    /// The provider-neutral engine refused the request.
    Engine(Reason),
    /// The engine answer failed independent validation of its bounded full evidence frame.
    InvalidAnswer,
    /// Required audit could not be committed.
    AuditUnavailable,
    /// Durable audit already contains the attempt, so delivery requires external reconciliation.
    AuditExisting,
    /// Audit history conflicts with the approved attempt identity or summary.
    AuditConflict,
    /// The packet has already been consumed or its attempted delivery is unresolved.
    Consumed,
    /// The local consumer failed after entering the release guard. Its effects are unknown.
    Indeterminate,
}

impl fmt::Display for HostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Invalid => "invalid host evidence input",
            Self::Scope => "host evidence audience mismatch",
            Self::Revision => "host evidence revision mismatch",
            Self::ObjectMismatch => "sealed evidence object does not match manifest",
            Self::Unavailable => "evidence authority or trusted clock unavailable",
            Self::Deadline => "evidence release deadline reached",
            Self::Sequence => "stale evidence epoch or attempt sequence",
            Self::Limit => "host evidence limit reached",
            Self::Engine(reason) => {
                return write!(formatter, "evidence engine refused: {reason:?}");
            }
            Self::InvalidAnswer => "invalid host evidence answer",
            Self::AuditUnavailable => "required evidence audit unavailable",
            Self::AuditExisting => "existing audit record requires reconciliation",
            Self::AuditConflict => "evidence audit record conflicts",
            Self::Consumed => "evidence attempt already consumed",
            Self::Indeterminate => "evidence consumer outcome requires reconciliation",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for HostError {}

/// A host-generated opaque key for an approved private audit partition.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct AuditScope(String);

impl AuditScope {
    /// Validate the shape of an opaque host-assigned key.
    ///
    /// # Errors
    /// Returns [`HostError::Invalid`] for empty or malformed keys.
    pub fn new(key: &str) -> Result<Self, HostError> {
        Ok(Self(input::label(key)?))
    }

    /// Opaque value for private audit persistence.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Idempotent audit intent recording one independently verified local transfer attempt.
///
/// The identity is `(scope, consent_epoch, sequence)`. This is a release intent.
/// The local consumer may fail or the process may stop after the intent is written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuditSummary {
    /// Host-assigned opaque partition key.
    pub scope: AuditScope,
    /// Exact consent epoch checked under the release guard.
    pub consent_epoch: u64,
    /// Positive host-assigned sequence within this grant's audit partition.
    pub sequence: u64,
    /// Required predicates independently verified in this answer.
    pub satisfied: usize,
    /// Qualified fragments selected in this answer.
    pub selected: usize,
    /// Planner evaluations in the accepted answer.
    pub evaluations: u64,
    /// Actual standalone framed bytes handed to the local consumer.
    pub wire_bytes: u64,
    /// Actual full framing after expansion.
    pub expanded_bytes: u64,
    /// Number of exact source reads performed by the engine before release.
    pub source_reads: u64,
}

/// Result of a host-controlled atomic, idempotent audit insert.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuditRecord {
    /// This invocation committed a new intent.
    Inserted,
    /// An identical intent was already committed by an earlier invocation.
    Existing,
    /// The identity exists with a different summary or attempted binding.
    Conflict,
    /// The writer cannot establish whether the intent committed.
    Unavailable,
}

/// Trusted local durable audit boundary, enabled only by explicit consent.
pub trait AuditWriter {
    /// Atomically add this summary if absent, or report its existing disposition.
    /// Called under the release guard. Implementations must be bounded and must not re-enter the host.
    fn record(&mut self, summary: &AuditSummary) -> AuditRecord;
}

/// An opaque, single-use plan. The packet can only be obtained through [`HostProfile::release`].
pub struct Prepared {
    permit: Option<Permit>,
    audit: Option<AuditSummary>,
}

/// An opt-in local host confined to one authenticated audience and exact immutable revision.
#[derive(Clone)]
pub struct HostProfile {
    inner: Arc<Inner>,
}

impl HostProfile {
    /// Attach already authenticated, scoped consent to opened immutable inputs.
    ///
    /// # Errors
    /// Rejects inconsistent scope, exact revision, clock, grant and authorized membership.
    pub fn new(
        consent: Consent,
        revision: impl Into<Arc<SealedRevision>>,
        clock: impl TrustedClock + 'static,
    ) -> Result<Self, HostError> {
        let inner = Inner::new(consent, revision.into(), clock)?;
        Ok(Self {
            inner: Arc::new(inner),
        })
    }

    /// Announce connectivity loss. Future operations must satisfy the original offline window.
    ///
    /// # Errors
    /// Returns [`HostError::Unavailable`] if current state cannot be accessed.
    pub fn disconnect(&self) -> Result<(), HostError> {
        self.inner.disconnect()
    }

    /// Reconnect only with a newly authenticated confirmation of the consent epoch.
    ///
    /// An older confirmation suspends access. A newer epoch permanently invalidates this grant.
    ///
    /// # Errors
    /// Returns [`HostError::Unavailable`] for a stale confirmation, revoked grant or uncertain clock.
    pub fn reconnect(&self, confirmed_epoch: u64) -> Result<(), HostError> {
        self.inner.reconnect(confirmed_epoch)
    }

    /// Apply a trusted monotonic revocation, including to all unreleased packets.
    ///
    /// # Errors
    /// Returns [`HostError::Sequence`] for a non-advancing epoch unless it repeats the current revocation.
    pub fn revoke(&self, epoch: u64) -> Result<(), HostError> {
        self.inner.revoke(epoch)
    }

    /// Prepare a freshly verified sealed full packet for exactly this audience and revision.
    ///
    /// The sequence is consumed at admission and is never reused in this profile. Raw model
    /// suggestions, unauthenticated audience values and commands are outside this interface.
    ///
    /// # Errors
    /// Refuses cross-audience, stale, unavailable, oversized, malformed or unsupported evidence.
    pub fn prepare(
        &self,
        audience: &Audience,
        revision: &RevisionId,
        sequence: u64,
        request: &PacketRequest,
    ) -> Result<Prepared, HostError> {
        self.inner.scope(audience, revision)?;
        if request.source.mode != Mode::Sealed || request.delivery != Delivery::Full {
            return Err(HostError::Invalid);
        }
        request.validate().map_err(HostError::Engine)?;
        let permit = self
            .inner
            .reserve(Some(sequence), request.limits.deadline_ms)?;
        let mut session = EvidenceSession::new(Source(&permit));
        let body = session.packet(request).map_err(|error| match error {
            Reason::Unavailable => HostError::Unavailable,
            reason => HostError::Engine(reason),
        })?;
        let stats = session.statistics();
        let verified = verify::frame(&permit, request, &body, stats)?;
        let audit = self
            .inner
            .grant
            .audit_scope
            .clone()
            .map(|scope| AuditSummary {
                scope,
                consent_epoch: permit.epoch,
                sequence: permit.sequence,
                satisfied: request.claims.len(),
                selected: verified.selected,
                evaluations: verified.evaluations,
                wire_bytes: stats.wire_bytes,
                expanded_bytes: stats.expanded_bytes,
                source_reads: stats.source_reads,
            });
        permit.install(body)?;
        Ok(Prepared {
            permit: Some(permit),
            audit,
        })
    }

    /// Validate live authority and synchronously pass the full frame to the approved consumer.
    ///
    /// The caller authenticates `audience` and supplies a bounded local consumer. The callback and
    /// audit writer execute under the same release guard as revocation and must not re-enter this
    /// profile. After the consumer starts, this packet cannot be consumed again even if it fails.
    ///
    /// # Errors
    /// Refuses stale authority, mismatched audience or revision, replay, uncommitted audit or
    /// an indeterminate consumer. A missing or existing required audit intent never permits release.
    pub fn release<T, E>(
        &self,
        audience: &Audience,
        revision: &RevisionId,
        prepared: &mut Prepared,
        audit: Option<&mut dyn AuditWriter>,
        consume: impl FnOnce(&[u8]) -> Result<T, E>,
    ) -> Result<T, HostError> {
        self.inner.scope(audience, revision)?;
        let permit = prepared.permit.as_ref().ok_or(HostError::Consumed)?;
        if !Arc::ptr_eq(&self.inner, &permit.host) {
            return Err(HostError::Scope);
        }
        let mut guard = self.inner.enter()?;
        self.inner.check(&mut guard, Some(permit))?;
        if let Some(summary) = &prepared.audit {
            let writer = audit.ok_or(HostError::AuditUnavailable)?;
            match writer.record(summary) {
                AuditRecord::Inserted => {}
                AuditRecord::Existing => return Err(HostError::AuditExisting),
                AuditRecord::Conflict => return Err(HostError::AuditConflict),
                AuditRecord::Unavailable => return Err(HostError::AuditUnavailable),
            }
        }
        self.inner.check(&mut guard, Some(permit))?;
        let frame = permit.take_body()?;
        prepared.permit.take();
        // Keep the guard live until this invocation of the local sink has finished.
        let outcome = consume(&frame).map_err(|_| HostError::Indeterminate);
        drop(guard);
        outcome
    }
}
