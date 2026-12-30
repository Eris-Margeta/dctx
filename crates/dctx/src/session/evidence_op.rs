// SPDX-License-Identifier: Apache-2.0
//! Bridge the existing session policy and injected source into evidence requests.

use super::Session;
use crate::evidence::{EvidenceSession, EvidenceSource, Reason};
use crate::{FileHandlingDecision, OperationLimits};
use dctx_core::{facts::ReadGrant, ids::RelativePath};

impl Session {
    /// Borrow this session's source and authority for a series of evidence requests.
    /// Captures and parser facts expire when the borrowed session is dropped.
    pub fn evidence(&mut self) -> EvidenceSession<&mut Self> {
        EvidenceSession::new(self)
    }
}

impl EvidenceSource for &mut Session {
    fn read(&mut self, path: &str, max_bytes: u64) -> Result<Vec<u8>, Reason> {
        let relative = RelativePath::parse(path).map_err(|_| Reason::Invalid)?;
        self.authorize(path).map_err(|_| Reason::Unavailable)?;
        self.cancel.checkpoint().map_err(|_| Reason::Cancelled)?;
        let grant = ReadGrant::authorize(&relative, FileHandlingDecision::Include, true)
            .ok_or(Reason::Unavailable)?;
        self.content_reads = self.content_reads.saturating_add(1);
        self.source
            .read(&grant, max_bytes)
            .map_err(|_| Reason::Unavailable)
    }

    fn epoch(&self) -> Result<u64, Reason> {
        self.cancel.checkpoint().map_err(|_| Reason::Cancelled)?;
        Ok(self.epoch)
    }

    fn limits(&self) -> Result<OperationLimits, Reason> {
        self.context_output_limits()
            .map_err(|_| Reason::Unavailable)
    }
}
