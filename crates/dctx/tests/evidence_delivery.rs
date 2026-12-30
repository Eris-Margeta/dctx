// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Real packet transfer, validation, expiry and reset through the public host API.
#![cfg(feature = "evidence")]
#![forbid(unsafe_code)]

use dctx::evidence::{
    Channel, Claim, Delivery, EvidenceSession, EvidenceSource, Limits, Mode, PacketRequest, Reason,
    delivery::{AckStatus, LeaseVerifier, ReceiverLedger, ReferenceCheck, ReferenceMode},
};
use serde_json::Value;
use std::cell::Cell;

#[derive(Default)]
struct Source {
    reads: usize,
    edit: bool,
    revoke: bool,
}

impl EvidenceSource for Source {
    fn epoch(&self) -> Result<u64, Reason> {
        Ok(u64::from(self.reads > 0 && self.revoke))
    }

    fn read(&mut self, path: &str, _max_bytes: u64) -> Result<Vec<u8>, Reason> {
        self.reads += 1;
        if path != "file.txt" {
            return Err(Reason::Unavailable);
        }
        Ok(vec![
            if self.edit && self.reads > 1 {
                b'b'
            } else {
                b'a'
            };
            4096
        ])
    }

    fn tokens(&self, frame: &[u8]) -> Option<u64> {
        Some(frame.len() as u64)
    }
}

struct Proof(Cell<u64>);
impl LeaseVerifier for Proof {
    fn verify(&self, check: &ReferenceCheck<'_>) -> Option<u64> {
        assert_eq!(check.mode, ReferenceMode::Reconstructible);
        let left = self.0.get().checked_sub(1)?;
        self.0.set(left);
        Some(100)
    }
}
fn request() -> PacketRequest {
    let claim = Claim::Range {
        id: "whole".into(),
        path: "file.txt".into(),
        start: 0,
        end: 4096,
    };
    let mut req = PacketRequest::new("ask", vec![claim], Limits::bytes(8192));
    req.delivery = Delivery::AllowRefs;
    req.receiver = Some("dest".into());
    req.epoch = Some(0);
    req
}

#[test]
fn actual_reference_requires_transfer_ack_and_live_proof() {
    let mut ledger = ReceiverLedger::new(1).unwrap();
    let grant = ledger.register("dest", "project-and-window").unwrap();
    let mut session = EvidenceSession::new(Source::default());
    let proof = Proof(Cell::new(0));
    let mut req = request();
    let mut channel = Channel {
        ledger: &mut ledger,
        grant: &grant,
        verifier: &proof,
        mode: ReferenceMode::Reconstructible,
        now: &|| 1,
        use_until: 100,
    };
    let mut frame = Value::Null;
    let offer = session
        .deliver(&req, &mut channel, |wire| {
            frame = serde_json::from_slice(wire).unwrap();
            Ok(())
        })
        .unwrap()
        .unwrap();
    let id = frame["fragments"][0]["payload_id"].as_str().unwrap();
    assert_eq!(frame["fragments"][0]["mode"], "full");
    assert_eq!(frame["offer"].as_str().unwrap().len(), 32);
    assert_eq!(
        channel.ledger.ack(&grant, offer, &[id], 1),
        Ok(AckStatus::Recorded)
    );
    req.limits.wire_bytes = 1500;
    assert_eq!(
        session.deliver(&req, &mut channel, |_| panic!("ACK alone")),
        Err(Reason::Budget)
    );
    proof.0.set(1);
    assert_eq!(
        session.deliver(&req, &mut channel, |_| panic!("proof lost during release")),
        Err(Reason::Stale)
    );
    proof.0.set(100);
    let mut short = Vec::new();
    assert_eq!(
        session.deliver(&req, &mut channel, |wire| {
            short = wire.to_vec();
            Ok(())
        }),
        Ok(None)
    );
    let compact: Value = serde_json::from_slice(&short).unwrap();
    assert_eq!(compact["receiver_epoch"], 0);
    assert_eq!(compact["fragments"][0]["mode"], "ref");
    assert_eq!(compact["fragments"][0]["payload_id"], id);
    assert!(compact["fragments"][0].get("content").is_none());
    let stats = session.statistics();
    assert_eq!(stats.wire_bytes, short.len() as u64);
    assert!(stats.expanded_bytes > 4096);
    req.limits.expanded_bytes = stats.expanded_bytes - 1;
    assert_eq!(
        session.deliver(&req, &mut channel, |_| panic!("expansion")),
        Err(Reason::Budget)
    );
    req.limits.expanded_bytes = stats.expanded_bytes;
    req.limits.exact_tokens = Some(stats.expanded_bytes - 1);
    assert_eq!(
        session.deliver(&req, &mut channel, |_| panic!("tokens")),
        Err(Reason::Budget)
    );
    req.limits.exact_tokens = None;
    let next = channel.ledger.reset(&grant, 1).unwrap();
    assert_eq!(
        session.deliver(&req, &mut channel, |_| panic!("old epoch")),
        Err(Reason::ResetRequired)
    );
    req.epoch = Some(next.epoch());
    channel.grant = &next;
    assert_eq!(
        session.deliver(&req, &mut channel, |_| panic!("no new ACK")),
        Err(Reason::Budget)
    );
}

#[test]
fn failed_send_cancels_the_offer_and_releases_capacity() {
    let mut ledger = ReceiverLedger::new(1).unwrap();
    let grant = ledger.register("dest", "project-and-window").unwrap();
    let proof = Proof(Cell::new(100));
    let mut session = EvidenceSession::new(Source::default());
    let mut channel = Channel {
        ledger: &mut ledger,
        grant: &grant,
        verifier: &proof,
        mode: ReferenceMode::Reconstructible,
        now: &|| 1,
        use_until: 100,
    };
    for sequence in 1..=24 {
        assert_eq!(
            session.deliver(&request(), &mut channel, |_| Err(Reason::Io)),
            Err(Reason::Io)
        );
        assert!(
            channel
                .ledger
                .resolve_offer(&grant, 1, sequence, 1)
                .is_err()
        );
    }
    assert!(
        session
            .deliver(&request(), &mut channel, |_| Ok(()))
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_new_epoch_or_same_length_edit_blocks_release() {
    let mut req = request();
    req.source.mode = Mode::StrictLive;
    for (edit, revoke, expected) in [
        (true, false, Reason::Stale),
        (false, true, Reason::Unavailable),
    ] {
        let mut session = EvidenceSession::new(Source {
            reads: 0,
            edit,
            revoke,
        });
        assert_eq!(session.packet(&req), Err(expected));
        assert_eq!(session.statistics().wire_bytes, 0);
    }
}
