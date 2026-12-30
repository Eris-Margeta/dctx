// SPDX-License-Identifier: Apache-2.0
//! Effects are supplied explicitly. A session is confined to one source and authority.

use super::Reason;
use crate::OperationLimits;

/// Trusted host boundary for a single project, principal and audience.
///
/// Implementors must check current authority **before** every read and confine paths.
/// A changing source must expose a changing policy epoch on revocation/rebinding.
/// Never reuse a session across authority scopes. The engine does not discover roots.
pub trait EvidenceSource {
    /// Read exact authorized bytes without following links and within the inclusive cap.
    /// # Errors
    /// Return `Unavailable` for absent, denied and unobservable targets.
    fn read(&mut self, path: &str, max_bytes: u64) -> Result<Vec<u8>, Reason>;

    /// Confirm the current grant and epoch, including expiry and cancellation.
    /// # Errors
    /// Return `Unavailable` for revoked or uncertain authority.
    fn epoch(&self) -> Result<u64, Reason>;

    /// Upper bounds from the host, including any template ceilings.
    /// # Errors
    /// Refuse if effective policy cannot be established.
    fn limits(&self) -> Result<OperationLimits, Reason> {
        Ok(OperationLimits::default())
    }

    /// An immutable projection identity if this source can attest immutable reads.
    fn sealed_revision(&self) -> Option<&str> {
        None
    }

    /// Count a fully rendered frame, if this host has an exact tokenizer.
    fn tokens(&self, _frame: &[u8]) -> Option<u64> {
        None
    }
}
