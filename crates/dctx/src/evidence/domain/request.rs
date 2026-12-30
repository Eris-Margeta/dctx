// SPDX-License-Identifier: Apache-2.0
//! Public, versioned requests. No source capability or authority travels on the wire.

use dctx_core::ids::RelativePath;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Largest accepted request line before LF and largest evidence frame including LF.
pub const FRAME_LIMIT: usize = 1 << 20;
/// Upper bound across all files read during one evidence operation.
pub const READ_LIMIT: u64 = 16 << 20;
/// Bounds per-file allocations even for a host with a larger grant.
pub const FILE_LIMIT: u64 = 8 << 20;

/// Stable, content-free failure reason.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Reason {
    /// The caller cannot observe whether the target exists.
    Unavailable,
    /// No approved evidence for a claim.
    Unknown,
    /// More than one supported occurrence matched.
    Ambiguous,
    /// Parser or domain coverage is insufficient.
    Incomplete,
    /// A valid packet does not fit.
    Budget,
    /// Invalid arguments or malformed frame.
    Invalid,
    /// Required capability is unavailable.
    Unsupported,
    /// Input changed or pin expired.
    Stale,
    /// The receiver must start a fresh epoch.
    ResetRequired,
    /// A work, memory or source limit was reached.
    Limit,
    /// Bounded search ended without a feasible answer.
    SearchLimit,
    /// Caller cancelled the operation.
    Cancelled,
    /// An infrastructure operation failed.
    Io,
    /// An operation encountered inconsistent retained state.
    Corrupt,
    /// A reservation is currently held elsewhere.
    Busy,
}

impl Reason {
    /// One-shot process exit category.
    #[must_use]
    pub fn exit_code(self) -> i32 {
        match self {
            Self::Unknown | Self::Unavailable | Self::Ambiguous | Self::Incomplete => 1,
            Self::Unsupported
            | Self::Invalid
            | Self::Stale
            | Self::Budget
            | Self::ResetRequired => 2,
            _ => 3,
        }
    }
}

/// A source guarantee declared by the consumer.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Exact material captured during this operation.
    Captured,
    /// Revalidate the authorized inputs again before output.
    StrictLive,
    /// A host-provided immutable source.
    Sealed,
}

/// Pin selection. Handles are scoped to one session.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSelector {
    /// Freshness requested.
    pub mode: Mode,
    /// Optional exact input identity to match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
}

/// Hard response budgets. Optional fields can only narrow host ceilings.
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// Final transfer, including all evidence metadata and LF.
    pub wire_bytes: u64,
    /// Full self-contained representation.
    pub expanded_bytes: u64,
    /// Estimate over the encoded frame, independent of provider billing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_tokens: Option<u64>,
    /// Requires a trusted final tokenizer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact_tokens: Option<u64>,
    /// Maximum planner evaluations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluations: Option<u32>,
    /// Elapsed time in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_ms: Option<u64>,
    /// Restrict source and planner work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_units: Option<u64>,
}

impl Limits {
    /// Apply the same cap to the wire and the fully expanded packet.
    #[must_use]
    pub fn bytes(n: u64) -> Self {
        Self {
            wire_bytes: n,
            expanded_bytes: n,
            estimated_tokens: None,
            exact_tokens: None,
            evaluations: None,
            deadline_ms: None,
            work_units: None,
        }
    }
}

/// A file-local predicate. Name matching never guesses among candidates.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Claim {
    /// An exact half-open byte interval.
    Range {
        /// Unique local name.
        id: String,
        /// Relative file.
        path: String,
        /// First byte.
        start: u64,
        /// Exclusive end.
        end: u64,
    },
    /// A unique syntactic declaration in a file.
    Declaration {
        /// Unique local name.
        id: String,
        /// Relative file.
        path: String,
        /// Exact qualified symbol.
        symbol: String,
    },
    /// One direct parent/child relation between file-local declarations.
    Relation {
        /// Unique local name.
        id: String,
        /// Relative file.
        path: String,
        /// Qualified enclosing declaration.
        from: String,
        /// Qualified contained declaration.
        to: String,
        /// Requested relation kind.
        edge: String,
    },
}

impl Claim {
    /// Caller-issued name, never an authority.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Range { id, .. } | Self::Declaration { id, .. } | Self::Relation { id, .. } => id,
        }
    }

    /// The sole file consulted for this predicate.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::Range { path, .. }
            | Self::Declaration { path, .. }
            | Self::Relation { path, .. } => path,
        }
    }

    /// Tests for predicates that require a qualified syntax parser.
    #[must_use]
    pub fn needs_syntax(&self) -> bool {
        !matches!(self, Self::Range { .. })
    }

    fn validate(&self) -> Result<(), Reason> {
        let path = RelativePath::parse(self.path()).map_err(|_| Reason::Invalid)?;
        if path.is_root() || !valid_name(self.id()) {
            return Err(Reason::Invalid);
        }
        let symbol_ok =
            |name: &str| !name.is_empty() && name.len() <= 1024 && !name.contains(char::is_control);
        match self {
            Self::Range { start, end, .. } if start > end || *end > FILE_LIMIT => {
                Err(Reason::Invalid)
            }
            Self::Declaration { symbol, .. } if !symbol_ok(symbol) => Err(Reason::Invalid),
            Self::Relation { from, to, .. } if !symbol_ok(from) || !symbol_ok(to) => {
                Err(Reason::Invalid)
            }
            Self::Relation { edge, .. } if edge != "contains" => Err(Reason::Unsupported),
            _ if self.needs_syntax()
                && (!cfg!(feature = "syntax-rust") || !self.path().ends_with(".rs")) =>
            {
                Err(Reason::Unsupported)
            }
            _ => Ok(()),
        }
    }
}

/// The receiver must negotiate proofs before a reference can replace content.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// Omit no selected payload bytes.
    Full,
    /// Permit only independently verifiable substitutions.
    AllowRefs,
}

/// Provider-neutral, bounded packet request.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PacketRequest {
    /// Contract major.
    pub v: u32,
    /// Correlation ID.
    pub id: String,
    /// Always `packet`.
    pub op: String,
    /// Source guarantee and optional expected pin.
    pub source: SourceSelector,
    /// All claims are required.
    pub claims: Vec<Claim>,
    /// Hard limits.
    pub limits: Limits,
    /// Full or negotiated references.
    pub delivery: Delivery,
    /// Session-local receiver handle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receiver: Option<String>,
    /// Exact receiver epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epoch: Option<u64>,
}

pub(crate) fn valid_name(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

impl PacketRequest {
    /// Build a self-contained request with captured inputs.
    #[must_use]
    pub fn new(id: impl Into<String>, claims: Vec<Claim>, limits: Limits) -> Self {
        Self {
            v: 1,
            id: id.into(),
            op: "packet".into(),
            source: SourceSelector {
                mode: Mode::Captured,
                pin: None,
            },
            claims,
            limits,
            delivery: Delivery::Full,
            receiver: None,
            epoch: None,
        }
    }

    /// Validate every claim before opening the first source.
    /// # Errors
    /// Invalid names, duplicate requirements, unsupported capabilities or unsafe limits.
    pub fn validate(&self) -> Result<(), Reason> {
        if self.v != 1 {
            return Err(Reason::Unsupported);
        }
        let l = self.limits;
        let positive = |x: Option<u64>| x.is_none_or(|v| (1..=(1u64 << 53) - 1).contains(&v));
        if self.op != "packet"
            || !valid_name(&self.id)
            || !(1..=64).contains(&self.claims.len())
            || !(1..=FRAME_LIMIT as u64).contains(&l.wire_bytes)
            || !(1..=FRAME_LIMIT as u64).contains(&l.expanded_bytes)
            || !positive(l.estimated_tokens)
            || !positive(l.exact_tokens)
            || !positive(l.deadline_ms)
            || !positive(l.work_units)
            || l.evaluations.is_some_and(|v| !(1..=65536).contains(&v))
            || self.source.pin.as_deref().is_some_and(|x| !valid_name(x))
            || self.receiver.as_deref().is_some_and(|x| !valid_name(x))
            || self.epoch.is_some_and(|x| x >= 1u64 << 53)
            || match self.delivery {
                Delivery::Full => self.receiver.is_some() || self.epoch.is_some(),
                Delivery::AllowRefs => self.receiver.is_none() || self.epoch.is_none(),
            }
        {
            return Err(Reason::Invalid);
        }
        let mut ids = BTreeSet::new();
        for claim in &self.claims {
            claim.validate()?;
            if !ids.insert(claim.id()) {
                return Err(Reason::Invalid);
            }
        }
        Ok(())
    }
}
