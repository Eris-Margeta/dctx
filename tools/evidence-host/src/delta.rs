// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Bounded immutable replay over one authenticated source journal.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use crate::authority::{Inner, Permit};
use crate::input::{MAX_ENTRIES, label};
use crate::{Audience, HostError, HostProfile, InputKey, Manifest, RevisionId, SealedRevision};

mod material;

use material::{materialize, validate_batch};

const MAX_EDITS: usize = 256;
const MAX_NEW_BYTES: u64 = 16 << 20;
const RECEIPTS: usize = 16;

/// The opened root binding allocated by the authenticated source host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RootBinding(String);

impl RootBinding {
    /// Validate the shape of an already authenticated root binding.
    ///
    /// # Errors
    /// Returns [`HostError::Invalid`] for empty or malformed keys.
    pub fn new(key: &str) -> Result<Self, HostError> {
        Ok(Self(label(key)?))
    }
}

/// Explicit upper bounds for changed inputs and flat target metadata validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeltaLimits {
    /// Maximum edited paths, including both halves of a rename.
    pub edits: usize,
    /// Maximum newly supplied bytes, before object hashing.
    pub new_bytes: u64,
    /// Maximum entries in both the base and candidate manifest.
    pub manifest_entries: usize,
}

impl Default for DeltaLimits {
    fn default() -> Self {
        Self {
            edits: MAX_EDITS,
            new_bytes: MAX_NEW_BYTES,
            manifest_entries: MAX_ENTRIES,
        }
    }
}

/// Separately authenticated permission to ingest immutable changes for one root.
///
/// This capability authorizes bounded verification of the specified paths. A target
/// revision still needs its own exact read and release consent before use as evidence.
pub struct DeltaGrant {
    /// Exact root binding of the authorized source journal.
    pub root: RootBinding,
    /// Positive authenticated source generation. Replacing it requires a fresh pin.
    pub source_epoch: u64,
    /// Sequence already accounted for by the initial sealed snapshot.
    pub sequence_floor: u64,
    /// Exact paths allowed to change, including authorized prospective inserts.
    pub editable_paths: BTreeSet<InputKey>,
    /// Explicit validation limits for each batch.
    pub limits: DeltaLimits,
}

/// Replacement object asserted by a trusted batch.
pub enum DeltaObject {
    /// Bytes whose independently recomputed identity must equal `key`.
    Bytes {
        /// Algorithm-tagged expected dctx object key.
        key: String,
        /// Exact replacement bytes.
        bytes: Vec<u8>,
    },
    /// Reuse the verified object from the deleted source of this exact rename.
    Moved {
        /// Identical dctx object key of the source and destination.
        key: String,
    },
}

impl DeltaObject {
    fn key(&self) -> &str {
        match self {
            Self::Bytes { key, .. } | Self::Moved { key } => key,
        }
    }
}

/// Conditional change of one confined path.
pub struct DeltaEdit {
    /// Path within the authenticated editable set.
    pub path: InputKey,
    /// Expected previous object key. `None` asserts prior absence.
    pub expected: Option<String>,
    /// Verified replacement, or `None` for a tombstone.
    pub replacement: Option<DeltaObject>,
    /// A shared batch-local ID linking the tombstone and insertion of a pure rename.
    pub rename: Option<String>,
}

/// One complete atomic entry in the authenticated source journal.
pub struct DeltaBatch {
    /// Root binding asserted by the authenticated source.
    pub root: RootBinding,
    /// Source epoch asserted by the authenticated source.
    pub source_epoch: u64,
    /// Positive sequence for this whole batch, including any linked rename.
    pub sequence: u64,
    /// Exact committed revision that is the parent of this batch.
    pub from: RevisionId,
    /// Independently attested complete target manifest.
    pub target: Manifest,
    /// Complete affected membership, asserted by the authenticated source.
    pub complete: bool,
    /// Strictly ascending, duplicate-free UTF-8 paths, including tombstones.
    pub edits: Vec<DeltaEdit>,
}

/// In-memory cursor coupled to a single chain's accepted immutable revision.
#[derive(Clone, Debug)]
pub struct DeltaCursor {
    identity: Arc<()>,
    source_epoch: u64,
    sequence: u64,
    revision: RevisionId,
}

impl DeltaCursor {
    /// Authenticated source generation.
    #[must_use]
    pub fn source_epoch(&self) -> u64 {
        self.source_epoch
    }

    /// Highest contiguous committed source sequence.
    #[must_use]
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Exact manifest named by this accepted cursor.
    #[must_use]
    pub fn revision(&self) -> &RevisionId {
        &self.revision
    }
}

/// One accepted immutable source vector. Opening an evidence profile needs a separate exact grant.
pub struct DeltaHead {
    /// Committed position for this revision.
    pub cursor: DeltaCursor,
    /// Object-verified sealed inputs, sharing unchanged immutable buffers.
    pub revision: Arc<SealedRevision>,
}

/// Result of publishing or acknowledging an authorized immutable batch.
#[non_exhaustive]
pub enum DeltaOutcome {
    /// A complete validated successor and its cursor committed together.
    Applied(DeltaHead),
    /// Exact replay of a recently committed batch. The cursor is the current accepted prefix.
    Duplicate(DeltaCursor),
}

/// Typed replay refusal. Source paths and unauthorized membership are excluded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum DeltaError {
    /// Host authority, clock, deadline or connection refused the operation.
    Host(HostError),
    /// Delta scope or target project does not match the authorized chain.
    Scope,
    /// An older source generation cannot be applied.
    SourceEpoch,
    /// Cursor is foreign or no longer authorizes publication from the current revision.
    StaleCursor,
    /// A writer is already staging a batch in this chain.
    Busy,
    /// A sequence was skipped.
    Gap,
    /// A used sequence has conflicting content, or its replay proof is no longer retained.
    Conflict,
    /// The batch's parent does not match the committed revision.
    ParentMismatch,
    /// Malformed, incomplete or unverifiable delta evidence.
    InvalidBatch,
    /// A negotiated limit was exceeded without committing a successor.
    Limit,
    /// The source reported loss, a reset or another integrity failure. Re-pin from a complete snapshot.
    NeedsRebuild,
}

impl From<HostError> for DeltaError {
    fn from(error: HostError) -> Self {
        Self::Host(error)
    }
}

impl fmt::Display for DeltaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Host(error) => return error.fmt(formatter),
            Self::Scope => "delta scope mismatch",
            Self::SourceEpoch => "stale delta source epoch",
            Self::StaleCursor => "foreign or stale delta cursor",
            Self::Busy => "delta writer busy",
            Self::Gap => "delta sequence gap",
            Self::Conflict => "delta sequence replay cannot be verified",
            Self::ParentMismatch => "incorrect delta parent revision",
            Self::InvalidBatch => "invalid or incomplete delta batch",
            Self::Limit => "delta validation limit reached",
            Self::NeedsRebuild => "delta chain requires a fresh sealed pin",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for DeltaError {}

struct State {
    head: Arc<SealedRevision>,
    sequence: u64,
    receipts: VecDeque<(u64, String)>,
    lost: bool,
}

/// Contiguous in-memory source replay under the originating online host profile.
pub struct DeltaChain {
    host: Arc<Inner>,
    grant: DeltaGrant,
    identity: Arc<()>,
    state: Mutex<State>,
    writer: Mutex<()>,
}

impl DeltaChain {
    /// Start from an exact sealed snapshot and a separately authorized editable root.
    ///
    /// # Errors
    /// Refuses foreign audiences, stale revisions, partial manifest visibility, invalid
    /// source grant limits, absent authority and disconnected use.
    pub fn new(
        host: &HostProfile,
        audience: &Audience,
        initial_revision: &RevisionId,
        grant: DeltaGrant,
    ) -> Result<Self, DeltaError> {
        host.inner.scope(audience, initial_revision)?;
        let head = Arc::clone(&host.inner.revision);
        if host.inner.grant.paths.len() != head.objects.len() {
            return Err(DeltaError::Scope);
        }
        if grant.source_epoch == 0
            || grant.limits.edits == 0
            || grant.limits.edits > MAX_EDITS
            || grant.limits.new_bytes > MAX_NEW_BYTES
            || grant.limits.manifest_entries == 0
            || grant.limits.manifest_entries > MAX_ENTRIES
            || head.objects.len() > grant.limits.manifest_entries
            || grant.editable_paths.len() > MAX_ENTRIES
        {
            return Err(DeltaError::Limit);
        }
        {
            let mut authority = host.inner.enter()?;
            host.inner.check_delta(&mut authority, None)?;
        }
        let sequence = grant.sequence_floor;
        Ok(Self {
            host: Arc::clone(&host.inner),
            grant,
            identity: Arc::new(()),
            state: Mutex::new(State {
                head,
                sequence,
                receipts: VecDeque::new(),
                lost: false,
            }),
            writer: Mutex::new(()),
        })
    }

    /// Read the already accepted prefix. This operation makes no assertion about current upstream head.
    ///
    /// # Errors
    /// Refuses disconnected use, unavailable authority and a dirty replay frontier.
    pub fn head(&self) -> Result<DeltaHead, DeltaError> {
        let mut authority = self.host.enter()?;
        self.host.check_delta(&mut authority, None)?;
        let state = self.lock_state()?;
        Self::require_clean(&state)?;
        Ok(self.make_head(&state))
    }

    /// Invalidate this chain after a trusted event-loss or reset notification.
    /// An independently consented historical revision remains exact.
    ///
    /// # Errors
    /// Returns a host error when current replay state cannot be accessed.
    pub fn mark_lost(&self) -> Result<(), DeltaError> {
        self.lock_state()?.lost = true;
        Ok(())
    }

    /// Commit one complete batch or recognize an authenticated exact duplicate.
    ///
    /// Candidate validation runs against an immutable parent and can be interrupted by
    /// revocation or disconnect. A single guarded state update publishes both the
    /// target and cursor. Already retained historical inputs remain immutable.
    ///
    /// # Errors
    /// Refuses widened scope, gaps, resets, conflicting or unproved replays, malformed
    /// changes, stale publications and out-of-budget validation. An integrity failure
    /// requires re-pinning from a newly opened authoritative snapshot.
    pub fn apply(
        &self,
        cursor: &DeltaCursor,
        batch: DeltaBatch,
    ) -> Result<DeltaOutcome, DeltaError> {
        if batch.root != self.grant.root || batch.target.project != self.host.grant.audience.project
        {
            return Err(DeltaError::Scope);
        }
        if !Arc::ptr_eq(&self.identity, &cursor.identity)
            || cursor.source_epoch != self.grant.source_epoch
        {
            return Err(DeltaError::StaleCursor);
        }
        let permit = self.host.reserve(None, None)?;
        let _writer = self.writer.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => DeltaError::Busy,
            TryLockError::Poisoned(_) => DeltaError::Host(HostError::Unavailable),
        })?;
        self.checkpoint(&permit)?;
        let (base, sequence, prior) = {
            let mut authority = self.host.enter()?;
            self.host.check_delta(&mut authority, Some(&permit))?;
            let mut state = self.lock_state()?;
            Self::require_clean(&state)?;
            if batch.source_epoch < self.grant.source_epoch {
                return Err(DeltaError::SourceEpoch);
            }
            if batch.source_epoch > self.grant.source_epoch {
                return Self::invalidate(&mut state, DeltaError::NeedsRebuild);
            }
            if batch.sequence <= state.sequence {
                let prior = state
                    .receipts
                    .iter()
                    .find(|(sequence, _)| *sequence == batch.sequence)
                    .map(|(_, digest)| digest.clone());
                let Some(prior) = prior else {
                    return Self::invalidate(&mut state, DeltaError::Conflict);
                };
                (Arc::clone(&state.head), state.sequence, Some(prior))
            } else {
                if cursor.sequence != state.sequence
                    || cursor.revision != state.head.manifest.revision
                {
                    return Err(DeltaError::StaleCursor);
                }
                if state.sequence.checked_add(1) != Some(batch.sequence) {
                    return Self::invalidate(&mut state, DeltaError::Gap);
                }
                if batch.from != state.head.manifest.revision {
                    return Self::invalidate(&mut state, DeltaError::ParentMismatch);
                }
                (Arc::clone(&state.head), state.sequence, None)
            }
        };
        let mut work = || self.checkpoint(&permit);
        let validated = validate_batch(&self.grant, &batch, &mut work);
        let digest = match validated {
            Ok(digest) => digest,
            Err(DeltaError::InvalidBatch) => {
                return self.fail_integrity(&permit, DeltaError::InvalidBatch);
            }
            Err(error) => return Err(error),
        };
        if let Some(prior) = prior {
            let mut authority = self.host.enter()?;
            self.host.check_delta(&mut authority, Some(&permit))?;
            let mut state = self.lock_state()?;
            Self::require_clean(&state)?;
            if prior != digest {
                return Self::invalidate(&mut state, DeltaError::Conflict);
            }
            return Ok(DeltaOutcome::Duplicate(self.make_cursor(&state)));
        }
        let next_sequence = batch.sequence;
        let next = match materialize(&self.grant, &base, batch, &mut work) {
            Ok(next) => next,
            Err(DeltaError::InvalidBatch) => {
                return self.fail_integrity(&permit, DeltaError::InvalidBatch);
            }
            Err(error) => return Err(error),
        };
        let mut authority = self.host.enter()?;
        self.host.check_delta(&mut authority, Some(&permit))?;
        let mut state = self.lock_state()?;
        Self::require_clean(&state)?;
        if state.sequence != sequence || !Arc::ptr_eq(&state.head, &base) {
            return Err(DeltaError::StaleCursor);
        }
        state.head = Arc::new(next);
        state.sequence = next_sequence;
        if state.receipts.len() == RECEIPTS {
            state.receipts.pop_front();
        }
        let sequence = state.sequence;
        state.receipts.push_back((sequence, digest));
        Ok(DeltaOutcome::Applied(self.make_head(&state)))
    }

    fn lock_state(&self) -> Result<MutexGuard<'_, State>, DeltaError> {
        self.state
            .lock()
            .map_err(|_| DeltaError::Host(HostError::Unavailable))
    }

    fn checkpoint(&self, permit: &Permit) -> Result<(), DeltaError> {
        let mut authority = self.host.enter()?;
        self.host.check_delta(&mut authority, Some(permit))?;
        Ok(())
    }

    fn require_clean(state: &State) -> Result<(), DeltaError> {
        if state.lost {
            Err(DeltaError::NeedsRebuild)
        } else {
            Ok(())
        }
    }

    fn fail_integrity(
        &self,
        permit: &Permit,
        error: DeltaError,
    ) -> Result<DeltaOutcome, DeltaError> {
        let mut authority = self.host.enter()?;
        self.host.check_delta(&mut authority, Some(permit))?;
        let mut state = self.lock_state()?;
        Self::invalidate(&mut state, error)
    }

    fn invalidate<T>(state: &mut State, error: DeltaError) -> Result<T, DeltaError> {
        state.lost = true;
        Err(error)
    }

    fn make_cursor(&self, state: &State) -> DeltaCursor {
        DeltaCursor {
            identity: Arc::clone(&self.identity),
            source_epoch: self.grant.source_epoch,
            sequence: state.sequence,
            revision: state.head.manifest.revision.clone(),
        }
    }

    fn make_head(&self, state: &State) -> DeltaHead {
        DeltaHead {
            cursor: self.make_cursor(state),
            revision: Arc::clone(&state.head),
        }
    }
}
