// SPDX-License-Identifier: Apache-2.0
//! Host-only delivery. A byte match or a transfer receipt alone never authorizes reuse.

use super::super::{
    Delivery,
    delivery::{
        DeliveryError, LeaseVerifier, OfferId, ReceiverGrant, ReceiverLedger, ReferenceMode,
    },
};
use super::{EvidenceSession, EvidenceSource, PacketRequest, Reason, packet::Packet};
use std::collections::BTreeSet;

/// One authenticated destination. The host must serialize grant changes with release,
/// use a fresh incarnation after restart and enforce the same proof at consumption.
pub struct Channel<'a, V> {
    /// Receiver history confined to this host and incarnation.
    pub ledger: &'a mut ReceiverLedger,
    /// Host-issued grant bound to the exact source and receiver scope.
    pub grant: &'a ReceiverGrant,
    /// Independent, current proof of reconstruction or active residency.
    pub verifier: &'a V,
    /// Which guarantee the consumer accepts.
    pub mode: ReferenceMode,
    /// Trusted nondecreasing milliseconds in the same time domain as the ledger.
    pub now: &'a dyn Fn() -> u64,
    /// Exclusive deadline of the transfer, reference use and acknowledgement.
    pub use_until: u64,
}

fn reason(error: DeliveryError) -> Reason {
    match error {
        DeliveryError::Limit => Reason::Limit,
        DeliveryError::Invalid => Reason::Invalid,
        _ => Reason::ResetRequired,
    }
}

impl<V: LeaseVerifier> Channel<'_, V> {
    fn valid(&mut self, id: &str) -> Result<bool, Reason> {
        self.ledger
            .can_reference(
                self.grant,
                id,
                self.mode,
                (self.now)(),
                self.use_until,
                self.verifier,
            )
            .map_err(reason)
    }
}

impl<S: EvidenceSource> EvidenceSession<S> {
    /// Send a packet to an authenticated receiver. The callback must synchronously
    /// transfer the entire frame under a release guard or return an error. On error
    /// reconcile any partial or uncertain transfer before retrying. Never infer an ACK.
    ///
    /// The returned offer is acknowledgeable only for its full payloads. An all-reference
    /// packet needs no offer. Call the ledger's ACK method only for authenticated replies.
    /// # Errors
    /// Refuses revoked grants, uncertain proof, failed transfers and exceeded budgets.
    pub fn deliver<V: LeaseVerifier>(
        &mut self,
        req: &PacketRequest,
        channel: &mut Channel<'_, V>,
        send: impl FnOnce(&[u8]) -> Result<(), Reason>,
    ) -> Result<Option<OfferId>, Reason> {
        self.stats = super::Statistics::default();
        if req.delivery != Delivery::AllowRefs
            || req.receiver.as_deref() != Some(channel.grant.id())
            || req.epoch != Some(channel.grant.epoch())
        {
            return Err(Reason::ResetRequired);
        }
        channel
            .ledger
            .check_grant(channel.grant, (channel.now)(), channel.use_until)
            .map_err(reason)?;
        let mut prepared = self.capture(req)?;
        let mut packet =
            Packet::assemble(req, &prepared.capture, &self.source, &mut prepared.work)?;
        let mut refs = BTreeSet::new();
        let mut full = Vec::new();
        for id in packet.payloads() {
            if channel.valid(id)? {
                refs.insert(id.to_owned());
            } else {
                full.push(id);
            }
        }
        let grant = channel.grant;
        let offer = if full.is_empty() {
            None
        } else {
            Some(
                channel
                    .ledger
                    .prepare_offer(grant, &full, (channel.now)(), channel.use_until)
                    .map_err(reason)?,
            )
        };
        let transfer = (|| {
            packet.bind(grant.epoch(), offer);
            let expanded = packet.encode()?;
            packet.substitute(&refs);
            let wire = packet.encode()?;
            self.check_size(req, prepared.host, &wire, &expanded)?;
            self.validate_release(req, &prepared.capture, &mut prepared.work)?;
            for id in &refs {
                if !channel.valid(id)? {
                    return Err(Reason::Stale);
                }
            }
            prepared.work.checkpoint(&self.source)?;
            channel
                .ledger
                .check_grant(grant, (channel.now)(), channel.use_until)
                .map_err(reason)?;
            send(&wire)?;
            self.stats.wire_bytes = wire.len() as u64;
            self.stats.expanded_bytes = expanded.len() as u64;
            Ok(())
        })();
        if let Some(id) = offer {
            let at = (channel.now)();
            if transfer.is_err() {
                channel.ledger.cancel_offer(grant, id, at).map_err(reason)?;
            } else {
                channel.ledger.commit_offer(grant, id, at).map_err(reason)?;
            }
        }
        transfer.map(|()| offer)
    }
}
