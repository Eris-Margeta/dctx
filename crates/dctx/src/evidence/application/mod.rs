// SPDX-License-Identifier: Apache-2.0
//! Synchronous orchestration. No directory discovery or ambient cache is hidden here.

mod find;
mod input;
mod packet;
mod proof;
mod transfer;
mod wire;

use super::{EvidenceSource, FRAME_LIMIT, Mode, PacketRequest, Reason, domain::READ_LIMIT};
use input::{Capture, Facts, Work};
use packet::Packet;
use std::time::Instant;

pub use find::{FunctionFinder, FunctionMatch, FunctionScan, FunctionSource, find_function};
pub use transfer::Channel;
pub use wire::{Reply, Stream};

struct Prepared {
    capture: Capture,
    work: Work,
    host: crate::OperationLimits,
}

/// Per-operation metrics kept outside the stable evidence bytes.
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct Statistics {
    /// Number of direct, authorized source reads including strict validation.
    pub source_reads: u64,
    /// Bytes read across all attempts.
    pub source_bytes: u64,
    /// New syntax extractions.
    pub parsed_files: u64,
    /// Compatible file-local fact reuses.
    pub fact_hits: u64,
    /// Final transfer bytes for a successful packet.
    pub wire_bytes: u64,
    /// Bytes needed for the self-contained packet.
    pub expanded_bytes: u64,
}

/// A bounded local evidence session. The source must retain the same authority binding.
pub struct EvidenceSession<S> {
    source: S,
    facts: Facts,
    epoch: Option<u64>,
    stats: Statistics,
}

impl<S: EvidenceSource> EvidenceSession<S> {
    /// Start an ephemeral session with no delivery history or retained source text.
    #[must_use]
    pub fn new(source: S) -> Self {
        Self {
            source,
            facts: Facts::default(),
            epoch: None,
            stats: Statistics::default(),
        }
    }

    /// Opt in to a host-owned, persistent fact cache for this authority only.
    #[must_use]
    pub fn with_managed_facts(mut self, storage: super::ManagedFacts) -> Self {
        self.facts.disk = Some(storage);
        self
    }

    /// Last operation's measurements, independent of provider charges.
    #[must_use]
    pub fn statistics(&self) -> Statistics {
        self.stats
    }

    /// Discard all derived results and release the input capability.
    #[must_use]
    pub fn into_source(self) -> S {
        self.source
    }

    /// Verify and render all requested claims. Returns one complete UTF-8 frame with LF.
    /// # Errors
    /// Never returns partial evidence. Refuses stale, denied, unsupported and oversized inputs.
    pub fn packet(&mut self, req: &PacketRequest) -> Result<Vec<u8>, Reason> {
        let mut prepared = self.capture(req)?;
        let bytes =
            Packet::assemble(req, &prepared.capture, &self.source, &mut prepared.work)?.encode()?;
        self.check_size(req, prepared.host, &bytes, &bytes)?;
        self.validate_release(req, &prepared.capture, &mut prepared.work)?;
        self.stats.wire_bytes = bytes.len() as u64;
        self.stats.expanded_bytes = self.stats.wire_bytes;
        Ok(bytes)
    }

    fn capture(&mut self, req: &PacketRequest) -> Result<Prepared, Reason> {
        self.stats = Statistics::default();
        req.validate()?;
        let epoch = self.source.epoch()?;
        if self.epoch != Some(epoch) {
            self.facts.clear();
            self.epoch = Some(epoch);
        }
        let host = self.source.limits()?;
        let limits = req.limits;
        let mut work = Work {
            started: Instant::now(),
            deadline_ms: limits
                .deadline_ms
                .unwrap_or(2000)
                .min(2000)
                .min(host.deadline_ms.unwrap_or(u64::MAX)),
            remaining: READ_LIMIT
                .min(host.source_bytes.unwrap_or(u64::MAX))
                .min(host.memory_bytes.unwrap_or(u64::MAX)),
            file_limit: host.parse_bytes.unwrap_or(u64::MAX),
            units: limits
                .work_units
                .unwrap_or(50_000)
                .min(50_000)
                .min(host.work_units.unwrap_or(u64::MAX)),
            epoch,
        };
        if host.records.is_some_and(|n| req.claims.len() as u64 > n) {
            return Err(Reason::Limit);
        }
        if limits.exact_tokens.is_some() && self.source.tokens(&[]).is_none() {
            return Err(Reason::Unsupported);
        }
        let capture = Capture::take(
            &mut self.source,
            req,
            &mut work,
            &mut self.facts,
            &mut self.stats,
        )?;
        Ok(Prepared {
            capture,
            work,
            host,
        })
    }

    fn check_size(
        &self,
        req: &PacketRequest,
        host: crate::OperationLimits,
        bytes: &[u8],
        expanded: &[u8],
    ) -> Result<(), Reason> {
        let limits = req.limits;
        let cap = limits
            .expanded_bytes
            .min(host.encoded_bytes.unwrap_or(u64::MAX))
            .min(FRAME_LIMIT as u64);
        let token_cap = limits
            .estimated_tokens
            .unwrap_or(u64::MAX)
            .min(host.estimated_tokens.unwrap_or(u64::MAX));
        if bytes.len() as u64 > limits.wire_bytes
            || expanded.len() as u64 > cap
            || (expanded.len() as u64 * 2).div_ceil(7) > token_cap
        {
            return Err(Reason::Budget);
        }
        if let Some(max) = limits.exact_tokens
            && (self.source.tokens(expanded).ok_or(Reason::Unsupported)? > max
                || (bytes != expanded
                    && self.source.tokens(bytes).ok_or(Reason::Unsupported)? > max))
        {
            return Err(Reason::Budget);
        }
        Ok(())
    }

    fn validate_release(
        &mut self,
        req: &PacketRequest,
        capture: &Capture,
        work: &mut Work,
    ) -> Result<(), Reason> {
        if req.source.mode == Mode::StrictLive {
            capture.recheck(&mut self.source, work, &mut self.stats)?;
        }
        work.checkpoint(&self.source)
    }
}
