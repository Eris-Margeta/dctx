// SPDX-License-Identifier: Apache-2.0
//! Render the complete proof once. Mandatory file-local witnesses have no choice of issuer.
//! Identical payloads may satisfy multiple claims, each retaining its own citation.

use super::super::{EvidenceSource, Mode, PacketRequest, Reason};
use super::input::{Capture, Work};
use super::proof::{Citation, Witness, prove};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
struct VerifiedClaim<'a> {
    id: &'a str,
    state: &'static str,
    witness_ids: [String; 1],
    fragment_ids: [String; 1],
}

#[derive(Serialize)]
struct Fragment {
    id: String,
    role: &'static str,
    payload_id: String,
    citations: Vec<Citation>,
    requires: [String; 0],
    mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Packet<'a> {
    v: u32,
    id: &'a str,
    status: &'static str,
    pin: &'a str,
    guarantee: Mode,
    projection: &'a str,
    coverage: &'static str,
    claims: Vec<VerifiedClaim<'a>>,
    witnesses: Vec<Witness<'a>>,
    fragments: Vec<Fragment>,
    omissions: [String; 0],
    objective: &'static str,
    optimality: &'static str,
    evaluations: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    offer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    receiver_epoch: Option<u64>,
}

impl<'a> Packet<'a> {
    pub fn assemble(
        req: &'a PacketRequest,
        capture: &'a Capture,
        source: &impl EvidenceSource,
        work: &mut Work,
    ) -> Result<Self, Reason> {
        let mut order: Vec<_> = req.claims.iter().collect();
        order.sort_unstable_by_key(|c| c.id());
        let mut packet = Self {
            v: 1,
            id: &req.id,
            status: "ready",
            pin: &capture.pin,
            guarantee: req.source.mode,
            projection: &capture.projection,
            coverage: "complete",
            claims: Vec::new(),
            witnesses: Vec::new(),
            fragments: Vec::new(),
            omissions: [],
            objective: "wire",
            optimality: "optimal",
            evaluations: 1,
            offer: None,
            receiver_epoch: None,
        };
        let mut selected: BTreeMap<String, usize> = BTreeMap::new();
        let mut remaining = req.limits.expanded_bytes as usize;
        for (i, c) in order.into_iter().enumerate() {
            work.checkpoint(source)?;
            work.units = work.units.checked_sub(1).ok_or(Reason::Limit)?;
            let file = capture.files.get(c.path()).ok_or(Reason::Unavailable)?;
            let proof = prove(c, file, i + 1, req.limits.expanded_bytes as usize)?;
            let fragment = if let Some(&j) = selected.get(&proof.payload_id) {
                let kept = &mut packet.fragments[j];
                if kept.content.as_deref() != Some(&proof.content) {
                    return Err(Reason::Corrupt);
                }
                kept.citations.push(proof.citation);
                kept.id.clone()
            } else {
                remaining = remaining
                    .checked_sub(proof.content.len())
                    .ok_or(Reason::Budget)?;
                let j = packet.fragments.len();
                let id = format!("f{}", j + 1);
                selected.insert(proof.payload_id.clone(), j);
                packet.fragments.push(Fragment {
                    id: id.clone(),
                    role: "source",
                    payload_id: proof.payload_id,
                    citations: vec![proof.citation],
                    requires: [],
                    mode: "full",
                    content: Some(proof.content),
                });
                id
            };
            packet.claims.push(VerifiedClaim {
                id: c.id(),
                state: "satisfied",
                witness_ids: [proof.witness.id.clone()],
                fragment_ids: [fragment],
            });
            packet.witnesses.push(proof.witness);
        }
        Ok(packet)
    }

    pub fn payloads(&self) -> impl Iterator<Item = &str> {
        self.fragments.iter().map(|f| f.payload_id.as_str())
    }

    pub fn bind(&mut self, epoch: u64, offer: Option<super::super::delivery::OfferId>) {
        self.receiver_epoch = Some(epoch);
        self.offer = offer.map(|id| {
            let (incarnation, sequence) = id.parts();
            format!("{incarnation:016x}{sequence:016x}")
        });
    }

    pub fn substitute(&mut self, references: &std::collections::BTreeSet<String>) {
        for fragment in &mut self.fragments {
            if references.contains(&fragment.payload_id) {
                fragment.mode = "ref";
                fragment.content = None;
            }
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, Reason> {
        let mut bytes = serde_json::to_vec(self).map_err(|_| Reason::Io)?;
        bytes.push(b'\n');
        Ok(bytes)
    }
}
