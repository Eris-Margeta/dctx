// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Bounded, process-local delivery accounting. Reference use requires fresh host evidence.

use std::collections::{BTreeMap, BTreeSet};

const MAX_RECEIVERS: usize = 128;
const MAX_PAYLOAD_SLOTS: usize = 4_096;
const MAX_OFFERS_PER_RECEIVER: usize = 16;
const MAX_NAME_BYTES: usize = 128;
const MAX_SCOPE_BYTES: usize = 512;
const MAX_TTL_MS: u64 = 300_000;

/// Errors leave transport acceptance unchanged, except for expiry cleanup.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum DeliveryError {
    /// An identity, list, or time window is malformed.
    Invalid,
    /// The receiver ID already belongs to a grant in this incarnation.
    AlreadyRegistered,
    /// A receiver or offer is outside the current ledger and epoch, or has expired.
    Stale,
    /// The acknowledgement contradicts an earlier acknowledgement of this offer.
    Conflict,
    /// An accepted ID was not present in the full payload offer.
    Unoffered,
    /// A registry, payload, offer or counter limit was reached.
    Limit,
    /// The host clock moved backward. Open a fresh ledger on a reliable clock.
    ClockRegression,
}

/// Opaque authorization-independent binding to a receiver's current epoch.
#[derive(Clone, Eq, PartialEq)]
pub struct ReceiverGrant {
    id: String,
    scope: String,
    incarnation: u64,
    epoch: u64,
}

impl ReceiverGrant {
    /// Host-defined local receiver identity.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Opaque host key for the complete receiver contract.
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// Host-supplied receiving incarnation.
    pub fn incarnation(&self) -> u64 {
        self.incarnation
    }

    /// Current reset counter in this incarnation.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
}

/// Correlation key for a unique transfer attempt.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct OfferId {
    incarnation: u64,
    sequence: u64,
}

impl OfferId {
    /// Returns the incarnation and sequence for encoding.
    pub fn parts(self) -> (u64, u64) {
        (self.incarnation, self.sequence)
    }
}

/// Result of updating transport accounting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum AckStatus {
    /// The offered subset was acknowledged for the first time.
    Recorded,
    /// The exact same subset was previously acknowledged.
    Duplicate,
}

/// Required meaning of a reference at the final sink.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ReferenceMode {
    /// The receiver will expand and verify the bytes before use.
    Reconstructible,
    /// The exact authorized bytes remain in the current active context.
    ActiveContext,
}

/// Complete receiver binding and required lifetime for one verification.
pub struct ReferenceCheck<'a> {
    /// Current receiver, scope, incarnation and epoch.
    pub grant: &'a ReceiverGrant,
    /// Previously acknowledged full payload ID.
    pub payload_id: &'a str,
    /// Exact desired guarantee.
    pub mode: ReferenceMode,
    /// Explicit monotonic time in milliseconds.
    pub now: u64,
    /// Guarantee must remain valid at least until this exclusive deadline.
    pub use_until: u64,
}

/// Trusted host boundary for current authority, evidence and receiver state.
pub trait LeaseVerifier {
    /// Return the exclusive deadline of a verified guarantee for this check.
    ///
    /// The host must bind the decision to current authority, the live evidence binding
    /// and the complete receiver contract. It must enforce the guarantee through use,
    /// including detecting eviction or revocation before consumption.
    fn verify(&self, check: &ReferenceCheck<'_>) -> Option<u64>;
}

#[derive(Default)]
struct Receiver {
    scope: String,
    epoch: u64,
    offers: BTreeMap<OfferId, Offer>,
    delivered: BTreeSet<String>,
}

struct Offer {
    expires_at: u64,
    payloads: BTreeSet<String>,
    state: OfferState,
}

enum OfferState {
    Prepared,
    Transferred,
    Acknowledged(BTreeSet<String>),
}

/// One in-memory ledger for a trusted host session.
///
/// Times use the host's monotonic millisecond clock. Serialize ledger operations
/// with receiver transfer, reset and guard-protected reference use. After reconnect
/// create a new ledger with a fresh incarnation supplied by the host.
pub struct ReceiverLedger {
    incarnation: u64,
    next_sequence: u64,
    last_now: u64,
    clock_valid: bool,
    receivers: BTreeMap<String, Receiver>,
}

impl ReceiverLedger {
    /// Opens an empty ledger. A nonzero incarnation must be fresh across reconnects.
    pub fn new(incarnation: u64) -> Result<Self, DeliveryError> {
        if incarnation == 0 {
            return Err(DeliveryError::Invalid);
        }
        Ok(Self {
            incarnation,
            next_sequence: 1,
            last_now: 0,
            clock_valid: true,
            receivers: BTreeMap::new(),
        })
    }

    /// Registers an exact receiver contract at epoch zero.
    ///
    /// The trusted host supplies scope, including the authorized principal, project,
    /// purpose, audience, destination configuration, window identity and wire format.
    pub fn register(
        &mut self,
        receiver_id: &str,
        scope: &str,
    ) -> Result<ReceiverGrant, DeliveryError> {
        if !self.clock_valid {
            return Err(DeliveryError::ClockRegression);
        }
        if !valid_name(receiver_id) || scope.is_empty() || scope.len() > MAX_SCOPE_BYTES {
            return Err(DeliveryError::Invalid);
        }
        if self.receivers.contains_key(receiver_id) {
            return Err(DeliveryError::AlreadyRegistered);
        }
        if self.receivers.len() >= MAX_RECEIVERS {
            return Err(DeliveryError::Limit);
        }
        self.receivers.insert(
            receiver_id.to_owned(),
            Receiver {
                scope: scope.to_owned(),
                ..Receiver::default()
            },
        );
        Ok(ReceiverGrant {
            id: receiver_id.to_owned(),
            scope: scope.to_owned(),
            incarnation: self.incarnation,
            epoch: 0,
        })
    }

    /// Reserves a unique attempt and capacity before encoding and transferring.
    ///
    /// Include only payloads to be transferred in full. An acknowledgement cannot
    /// advance delivery until the host commits a successful transfer.
    pub fn prepare_offer(
        &mut self,
        grant: &ReceiverGrant,
        payload_ids: &[&str],
        now: u64,
        expires_at: u64,
    ) -> Result<OfferId, DeliveryError> {
        self.observe_time(now)?;
        self.receiver(grant)?;
        if payload_ids.is_empty() || !valid_window(now, expires_at) {
            return Err(DeliveryError::Invalid);
        }
        self.prune_expired(now);
        if self.receiver(grant)?.offers.len() >= MAX_OFFERS_PER_RECEIVER
            || payload_ids.len() > (MAX_PAYLOAD_SLOTS - self.payload_slots()) / 3
        {
            return Err(DeliveryError::Limit);
        }
        let payloads = payload_set(payload_ids)?;
        let id = OfferId {
            incarnation: self.incarnation,
            sequence: self.next_sequence,
        };
        self.next_sequence = self
            .next_sequence
            .checked_add(1)
            .ok_or(DeliveryError::Limit)?;
        self.receiver_mut(grant)?.offers.insert(
            id,
            Offer {
                expires_at,
                payloads,
                state: OfferState::Prepared,
            },
        );
        Ok(id)
    }

    /// Makes a prepared offer acknowledgeable after an exact successful transfer.
    pub fn commit_offer(
        &mut self,
        grant: &ReceiverGrant,
        offer_id: OfferId,
        now: u64,
    ) -> Result<(), DeliveryError> {
        self.observe_time(now)?;
        let offer = self
            .receiver_mut(grant)?
            .offers
            .get_mut(&offer_id)
            .filter(|offer| now < offer.expires_at)
            .ok_or(DeliveryError::Stale)?;
        if !matches!(offer.state, OfferState::Prepared) {
            return Err(DeliveryError::Conflict);
        }
        offer.state = OfferState::Transferred;
        Ok(())
    }

    /// Releases the reservation after a failed transfer.
    pub fn cancel_offer(
        &mut self,
        grant: &ReceiverGrant,
        offer_id: OfferId,
        now: u64,
    ) -> Result<(), DeliveryError> {
        self.observe_time(now)?;
        let receiver = self.receiver_mut(grant)?;
        let offer = receiver.offers.get(&offer_id).ok_or(DeliveryError::Stale)?;
        if !matches!(offer.state, OfferState::Prepared) {
            return Err(DeliveryError::Conflict);
        }
        receiver.offers.remove(&offer_id);
        Ok(())
    }

    /// Records the listed full payloads after a transport that can publish its offer ID later.
    pub fn offer(
        &mut self,
        grant: &ReceiverGrant,
        payload_ids: &[&str],
        now: u64,
        expires_at: u64,
    ) -> Result<OfferId, DeliveryError> {
        let id = self.prepare_offer(grant, payload_ids, now, expires_at)?;
        self.commit_offer(grant, id, now)?;
        Ok(id)
    }

    /// Looks up a wire key within the exact current receiver contract.
    pub fn resolve_offer(
        &mut self,
        grant: &ReceiverGrant,
        incarnation: u64,
        sequence: u64,
        now: u64,
    ) -> Result<OfferId, DeliveryError> {
        self.observe_time(now)?;
        let id = OfferId {
            incarnation,
            sequence,
        };
        self.receiver(grant)?
            .offers
            .get(&id)
            .filter(|offer| now < offer.expires_at && !matches!(offer.state, OfferState::Prepared))
            .map(|_| id)
            .ok_or(DeliveryError::Stale)
    }

    /// Applies transport acceptance for a subset of a current, unexpired offer.
    ///
    /// Feed this only from the host's authenticated receiver channel. Reordered input
    /// for the same set is a duplicate. Conflicting sets leave accounting unchanged.
    pub fn ack(
        &mut self,
        grant: &ReceiverGrant,
        offer_id: OfferId,
        accepted: &[&str],
        now: u64,
    ) -> Result<AckStatus, DeliveryError> {
        self.observe_time(now)?;
        let receiver = self.receiver_mut(grant)?;
        let offer = receiver
            .offers
            .get_mut(&offer_id)
            .filter(|offer| now < offer.expires_at && !matches!(offer.state, OfferState::Prepared))
            .ok_or(DeliveryError::Stale)?;
        let accepted = payload_set(accepted)?;
        if let OfferState::Acknowledged(previous) = &offer.state {
            return if previous == &accepted {
                Ok(AckStatus::Duplicate)
            } else {
                Err(DeliveryError::Conflict)
            };
        }
        if !accepted.is_subset(&offer.payloads) {
            return Err(DeliveryError::Unoffered);
        }
        receiver.delivered.extend(accepted.iter().cloned());
        offer.state = OfferState::Acknowledged(accepted);
        Ok(AckStatus::Recorded)
    }

    /// Compare-and-swap reset using the grant's current epoch.
    ///
    /// The host must discard all plans for the old grant. This ledger never carries
    /// delivery or proofs across reset, even for byte-identical payloads.
    pub fn reset(
        &mut self,
        grant: &ReceiverGrant,
        now: u64,
    ) -> Result<ReceiverGrant, DeliveryError> {
        self.observe_time(now)?;
        let receiver = self.receiver_mut(grant)?;
        receiver.epoch = receiver.epoch.checked_add(1).ok_or(DeliveryError::Limit)?;
        receiver.offers.clear();
        receiver.delivered.clear();
        Ok(ReceiverGrant {
            epoch: receiver.epoch,
            ..grant.clone()
        })
    }

    /// Validate the current grant and a short, exclusive use window before any read or transfer.
    /// # Errors
    /// Refuses revoked grants, clock regressions, expiry and excessively long windows.
    pub fn check_grant(
        &mut self,
        grant: &ReceiverGrant,
        now: u64,
        until: u64,
    ) -> Result<(), DeliveryError> {
        self.observe_time(now)?;
        self.receiver(grant)?;
        if now >= until {
            return Err(DeliveryError::Stale);
        }
        if !valid_window(now, until) {
            return Err(DeliveryError::Invalid);
        }
        Ok(())
    }

    /// Checks reference eligibility. Recheck under the release guard and at use.
    ///
    /// A successful check is instantaneous evidence for the requested interval.
    /// No cached capability or earlier check is accepted on a later call.
    pub fn can_reference(
        &mut self,
        grant: &ReceiverGrant,
        payload_id: &str,
        mode: ReferenceMode,
        now: u64,
        use_until: u64,
        verifier: &impl LeaseVerifier,
    ) -> Result<bool, DeliveryError> {
        self.observe_time(now)?;
        let receiver = self.receiver(grant)?;
        if !valid_payload_id(payload_id) || !valid_window(now, use_until) {
            return Err(DeliveryError::Invalid);
        }
        if !receiver.delivered.contains(payload_id) {
            return Ok(false);
        }
        let check = ReferenceCheck {
            grant,
            payload_id,
            mode,
            now,
            use_until,
        };
        Ok(verifier
            .verify(&check)
            .is_some_and(|expires_at| expires_at >= use_until && valid_window(now, expires_at)))
    }

    fn observe_time(&mut self, now: u64) -> Result<(), DeliveryError> {
        if !self.clock_valid || now < self.last_now {
            self.clock_valid = false;
            for receiver in self.receivers.values_mut() {
                receiver.offers.clear();
                receiver.delivered.clear();
            }
            return Err(DeliveryError::ClockRegression);
        }
        self.last_now = now;
        Ok(())
    }

    fn prune_expired(&mut self, now: u64) {
        for receiver in self.receivers.values_mut() {
            receiver.offers.retain(|_, offer| now < offer.expires_at);
        }
    }

    fn receiver(&self, grant: &ReceiverGrant) -> Result<&Receiver, DeliveryError> {
        self.receivers
            .get(&grant.id)
            .filter(|receiver| {
                grant.incarnation == self.incarnation
                    && grant.epoch == receiver.epoch
                    && grant.scope == receiver.scope
            })
            .ok_or(DeliveryError::Stale)
    }

    fn receiver_mut(&mut self, grant: &ReceiverGrant) -> Result<&mut Receiver, DeliveryError> {
        self.receiver(grant)?;
        self.receivers
            .get_mut(&grant.id)
            .ok_or(DeliveryError::Stale)
    }

    fn payload_slots(&self) -> usize {
        self.receivers
            .values()
            .map(|receiver| {
                // Reserve enough slots to record every pending ACK atomically.
                receiver.delivered.len()
                    + receiver
                        .offers
                        .values()
                        .map(|offer| match &offer.state {
                            OfferState::Prepared | OfferState::Transferred => {
                                offer.payloads.len() * 3
                            }
                            OfferState::Acknowledged(accepted) => {
                                offer.payloads.len() + accepted.len()
                            }
                        })
                        .sum::<usize>()
            })
            .sum()
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn valid_payload_id(id: &str) -> bool {
    if id.len() > MAX_NAME_BYTES {
        return false;
    }
    let Some((digest, length)) = id
        .strip_prefix("chunk:v1:sha256:")
        .and_then(|id| id.split_once(':'))
    else {
        return false;
    };
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
        && length.bytes().all(|byte| byte.is_ascii_digit())
        && (length == "0" || !length.starts_with('0'))
        && length.parse::<u64>().is_ok()
}

fn valid_window(now: u64, end: u64) -> bool {
    end.checked_sub(now)
        .is_some_and(|ttl| (1..=MAX_TTL_MS).contains(&ttl))
}

fn payload_set(ids: &[&str]) -> Result<BTreeSet<String>, DeliveryError> {
    if ids.len() > MAX_PAYLOAD_SLOTS {
        return Err(DeliveryError::Limit);
    }
    let mut payloads = BTreeSet::new();
    for &id in ids {
        if !valid_payload_id(id) || !payloads.insert(id.to_owned()) {
            return Err(DeliveryError::Invalid);
        }
    }
    Ok(payloads)
}

#[cfg(test)]
mod tests;
