// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Single-audience consent, clock checks and bounded attempt admission.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use dctx::OperationLimits;
use dctx::evidence::{EvidenceSource, Reason};

use crate::{Audience, AuditScope, HostError, InputKey, RevisionId, SealedRevision};

const MAX_IN_FLIGHT: usize = 16;
const MAX_DEADLINE_MS: u64 = 2000;

/// The host's external, non-rollback clock evidence for this grant.
///
/// Implementations must provide the same time domain as the grant and remain
/// trustworthy during allowed disconnected use. This process detects backward
/// samples within its lifetime. Durable clock continuity is the host's responsibility.
pub trait TrustedClock: Send + Sync {
    /// A trusted time sample in milliseconds, or `None` when uncertain.
    fn now_ms(&self) -> Option<u64>;
}

/// A process grant already checked and issued by the surrounding host.
///
/// Supply only from authenticated authority. This package cannot establish the
/// authority of a configuration supplied by an untrusted caller.
pub struct Consent {
    /// Tenant, project, principal, recipient and purpose authorized together.
    pub audience: Audience,
    /// Exact authenticated manifest bound by the issuer.
    pub revision: RevisionId,
    /// Positive current consent epoch, monotonically advanced by trusted authority.
    pub epoch: u64,
    /// Trusted clock sample at or after which this grant can be used.
    pub not_before_ms: u64,
    /// First trusted clock sample at which the grant is expired.
    pub expires_ms: u64,
    /// Optional first forbidden sample for disconnected use. `None` requires current connectivity.
    pub offline_expires_ms: Option<u64>,
    /// Last sequence reserved by the trusted host before creating this profile.
    pub sequence_floor: u64,
    /// Exact membership visible under this grant.
    pub paths: BTreeSet<InputKey>,
    /// Host-defined hard ceilings within the engine ceilings.
    pub limits: OperationLimits,
    /// Optional opaque audit scope approved by the grant issuer.
    pub audit_scope: Option<AuditScope>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Connectivity {
    Online,
    Offline,
    Unconfirmed,
}

pub(crate) struct Authority {
    connection: Connectivity,
    epoch: u64,
    revoked: bool,
    last_time: Option<u64>,
    clock_failed: bool,
    sequence: u64,
    leases: Vec<Weak<Lease>>,
}

impl Authority {
    fn clear_leases(&mut self) {
        for lease in self.leases.drain(..).filter_map(|lease| lease.upgrade()) {
            lease.clear();
        }
    }

    fn reconnect_as(&mut self, connection: Connectivity) {
        if self.connection != connection {
            self.connection = connection;
            self.clear_leases();
        }
    }
}

struct Lease {
    deadline: u64,
    body: Mutex<Option<Vec<u8>>>,
}

impl Lease {
    fn clear(&self) {
        self.body
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }
}

pub(crate) struct Inner {
    pub(crate) grant: Consent,
    pub(crate) revision: Arc<SealedRevision>,
    pub(crate) seal: String,
    clock: Box<dyn TrustedClock>,
    state: Mutex<Authority>,
}

impl Inner {
    pub(crate) fn new(
        grant: Consent,
        revision: Arc<SealedRevision>,
        clock: impl TrustedClock + 'static,
    ) -> Result<Self, HostError> {
        if grant.audience.project != revision.manifest.project {
            return Err(HostError::Scope);
        }
        if grant.revision != revision.manifest.revision {
            return Err(HostError::Revision);
        }
        if grant.epoch == 0
            || grant.not_before_ms >= grant.expires_ms
            || grant
                .offline_expires_ms
                .is_some_and(|end| end <= grant.not_before_ms || end > grant.expires_ms)
            || grant.limits.deadline_ms == Some(0)
        {
            return Err(HostError::Invalid);
        }
        let seal = revision.seal_for(&grant.audience, &grant.paths)?;
        let state = Authority {
            connection: Connectivity::Online,
            epoch: grant.epoch,
            revoked: false,
            last_time: None,
            clock_failed: false,
            sequence: grant.sequence_floor,
            leases: Vec::new(),
        };
        let inner = Self {
            grant,
            revision,
            seal,
            clock: Box::new(clock),
            state: Mutex::new(state),
        };
        {
            let mut state = inner.enter()?;
            inner.check(&mut state, None)?;
        }
        Ok(inner)
    }

    pub(crate) fn enter(&self) -> Result<MutexGuard<'_, Authority>, HostError> {
        self.state.lock().map_err(|_| HostError::Unavailable)
    }

    fn sample(&self, state: &mut Authority) -> Result<u64, HostError> {
        if state.clock_failed {
            return Err(HostError::Unavailable);
        }
        let Some(now) = self
            .clock
            .now_ms()
            .filter(|now| state.last_time.is_none_or(|last| *now >= last))
        else {
            state.clock_failed = true;
            state.clear_leases();
            return Err(HostError::Unavailable);
        };
        state.last_time = Some(now);
        Ok(now)
    }

    pub(crate) fn check(
        &self,
        state: &mut Authority,
        attempt: Option<&Permit>,
    ) -> Result<u64, HostError> {
        if state.revoked || state.connection == Connectivity::Unconfirmed {
            return Err(HostError::Unavailable);
        }
        let now = self.sample(state)?;
        if now < self.grant.not_before_ms
            || now >= self.grant.expires_ms
            || (state.connection == Connectivity::Offline
                && self.grant.offline_expires_ms.is_none_or(|end| now >= end))
        {
            state.clear_leases();
            return Err(HostError::Unavailable);
        }
        if let Some(attempt) = attempt {
            let needed = Arc::downgrade(&attempt.lease);
            if attempt.epoch != state.epoch
                || !state.leases.iter().any(|lease| lease.ptr_eq(&needed))
            {
                return Err(HostError::Unavailable);
            }
            if now >= attempt.lease.deadline {
                attempt.lease.clear();
                return Err(HostError::Deadline);
            }
        }
        Ok(now)
    }

    pub(crate) fn scope(
        &self,
        audience: &Audience,
        revision: &RevisionId,
    ) -> Result<(), HostError> {
        if self.grant.audience != *audience {
            return Err(HostError::Scope);
        }
        if self.grant.revision != *revision {
            return Err(HostError::Revision);
        }
        Ok(())
    }

    pub(crate) fn reserve(
        self: &Arc<Self>,
        sequence: Option<u64>,
        deadline_ms: Option<u64>,
    ) -> Result<Permit, HostError> {
        let mut state = self.enter()?;
        let now = self.check(&mut state, None)?;
        if sequence.is_some_and(|sequence| sequence <= state.sequence) {
            return Err(HostError::Sequence);
        }
        if sequence.is_none() && state.connection != Connectivity::Online {
            return Err(HostError::Unavailable);
        }
        state.leases.retain(|weak| {
            let Some(lease) = weak.upgrade() else {
                return false;
            };
            if now >= lease.deadline {
                lease.clear();
                return false;
            }
            true
        });
        if state.leases.len() >= MAX_IN_FLIGHT {
            return Err(HostError::Limit);
        }
        let maximum = self
            .grant
            .limits
            .deadline_ms
            .unwrap_or(MAX_DEADLINE_MS)
            .min(MAX_DEADLINE_MS);
        let window = deadline_ms.unwrap_or(maximum).min(maximum);
        let cutoff = if state.connection == Connectivity::Offline {
            self.grant
                .offline_expires_ms
                .ok_or(HostError::Unavailable)?
        } else {
            self.grant.expires_ms
        };
        let deadline = now.checked_add(window).ok_or(HostError::Limit)?.min(cutoff);
        let lease = Arc::new(Lease {
            deadline,
            body: Mutex::new(None),
        });
        if let Some(sequence) = sequence {
            state.sequence = sequence;
        }
        state.leases.push(Arc::downgrade(&lease));
        Ok(Permit {
            host: Arc::clone(self),
            sequence: sequence.unwrap_or(0),
            epoch: state.epoch,
            lease,
        })
    }

    pub(crate) fn check_delta(
        &self,
        state: &mut Authority,
        permit: Option<&Permit>,
    ) -> Result<(), HostError> {
        self.check(state, permit)?;
        if state.connection != Connectivity::Online {
            return Err(HostError::Unavailable);
        }
        Ok(())
    }

    pub(crate) fn disconnect(&self) -> Result<(), HostError> {
        let mut state = self.enter()?;
        if state.connection == Connectivity::Online {
            state.reconnect_as(Connectivity::Offline);
        }
        Ok(())
    }

    pub(crate) fn reconnect(&self, confirmed_epoch: u64) -> Result<(), HostError> {
        let mut state = self.enter()?;
        if confirmed_epoch > state.epoch {
            state.epoch = confirmed_epoch;
            state.revoked = true;
        }
        if state.revoked || confirmed_epoch != state.epoch {
            state.reconnect_as(Connectivity::Unconfirmed);
            return Err(HostError::Unavailable);
        }
        state.reconnect_as(Connectivity::Online);
        self.check(&mut state, None)?;
        Ok(())
    }

    pub(crate) fn revoke(&self, epoch: u64) -> Result<(), HostError> {
        let mut state = self.enter()?;
        if epoch < state.epoch || (epoch == state.epoch && !state.revoked) {
            return Err(HostError::Sequence);
        }
        state.epoch = epoch;
        state.revoked = true;
        state.clear_leases();
        Ok(())
    }
}

pub(crate) struct Permit {
    pub(crate) host: Arc<Inner>,
    pub(crate) sequence: u64,
    pub(crate) epoch: u64,
    lease: Arc<Lease>,
}

impl Permit {
    pub(crate) fn install(&self, bytes: Vec<u8>) -> Result<(), HostError> {
        let mut state = self.host.enter()?;
        self.host.check(&mut state, Some(self))?;
        let mut body = self.lease.body.lock().map_err(|_| HostError::Unavailable)?;
        *body = Some(bytes);
        Ok(())
    }

    pub(crate) fn take_body(&self) -> Result<Vec<u8>, HostError> {
        let mut body = self.lease.body.lock().map_err(|_| HostError::Unavailable)?;
        body.take().ok_or(HostError::Consumed)
    }
}

pub(crate) struct Source<'a>(pub(crate) &'a Permit);

impl EvidenceSource for Source<'_> {
    fn read(&mut self, path: &str, max_bytes: u64) -> Result<Vec<u8>, Reason> {
        let host = &self.0.host;
        let mut state = host.enter().map_err(reason)?;
        host.check(&mut state, Some(self.0)).map_err(reason)?;
        let key = InputKey::parse(path).map_err(|_| Reason::Unavailable)?;
        if !host.grant.paths.contains(&key) {
            return Err(Reason::Unavailable);
        }
        let object = host.revision.objects.get(&key).ok_or(Reason::Unavailable)?;
        if object.value.len() as u64 > max_bytes {
            return Err(Reason::Limit);
        }
        // Authority stays locked through the bounded read. The store is immutable memory.
        Ok(object.value.to_vec())
    }

    fn epoch(&self) -> Result<u64, Reason> {
        let host = &self.0.host;
        let mut state = host.enter().map_err(reason)?;
        host.check(&mut state, Some(self.0)).map_err(reason)?;
        Ok(self.0.epoch)
    }

    fn limits(&self) -> Result<OperationLimits, Reason> {
        let host = &self.0.host;
        let mut state = host.enter().map_err(reason)?;
        let now = host.check(&mut state, Some(self.0)).map_err(reason)?;
        let cutoff = self.0.lease.deadline;
        Ok(host.grant.limits.intersect(OperationLimits {
            deadline_ms: Some(cutoff - now),
            ..OperationLimits::default()
        }))
    }

    fn sealed_revision(&self) -> Option<&str> {
        Some(&self.0.host.seal)
    }
}

fn reason(error: HostError) -> Reason {
    if matches!(error, HostError::Deadline | HostError::Limit) {
        Reason::Limit
    } else {
        Reason::Unavailable
    }
}
