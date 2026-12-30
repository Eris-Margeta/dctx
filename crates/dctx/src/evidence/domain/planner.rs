// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Deterministic prerequisite-closed evidence selection and actual-frame sizing.

use std::fmt;

mod compile;
mod search;

use compile::Prepared;
use search::Search;

type RenderResult = Result<Option<MeasuredLengths>, PlannerError>;

const MAX_EVALUATIONS: u32 = 65_536;

/// The minimum number of independent issuer groups required for a claim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaimDemand {
    /// A unique, nonempty request-local ID.
    pub id: String,
    /// Number of distinct authorized and qualified issuer groups required.
    pub groups: u16,
}

/// A verified issuer's qualified support for a required claim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IssuerSupport {
    /// The supported claim's request-local ID.
    pub claim: String,
    /// The issuer group assigned by trusted authority.
    pub group: String,
}

/// A fragment already admitted by the caller's authority and evidence checks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FragmentCandidate {
    /// A unique, nonempty fragment ID.
    pub id: String,
    /// Independently verified claim and issuer pairs. Duplicates count once.
    pub supports: Vec<IssuerSupport>,
    /// IDs of other admitted fragments required when this fragment is selected.
    pub prerequisites: Vec<String>,
    /// Whether this fragment can be expanded from an independently verified reference.
    pub valid_reference: bool,
    /// Nonbinding full-byte hint for the bounded search's coverage seed.
    pub estimated_full_bytes: u64,
}

/// The authorized finite planning universe for the current request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanProblem {
    /// Required claims. Optional exploration is a separate operation.
    pub claims: Vec<ClaimDemand>,
    /// Authorized candidates with valid proofs and admitted prerequisite IDs.
    pub candidates: Vec<FragmentCandidate>,
    /// Whether discovery exhausted the relevant permitted universe.
    pub discovery_complete: bool,
}

/// Hard physical limits and a deterministic search ceiling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlannerLimits {
    /// Maximum length of the complete encoded frame.
    pub wire_bytes: u64,
    /// Maximum length of the complete frame after expanding references.
    pub expanded_bytes: u64,
    /// Maximum number of selection states to inspect, including structural rejections.
    pub evaluations: u32,
}

/// The permitted delivery form of a selected fragment.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum Representation {
    /// Include the full fragment in the frame.
    Full,
    /// Include a reference whose exact expansion is independently guaranteed.
    Reference,
}

/// A selected fragment ID and its delivery form.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Selection {
    /// ID of the selected fragment.
    pub id: String,
    /// Delivery form chosen for the fragment.
    pub mode: Representation,
}

/// Lengths of a fully rendered packet, including its final metadata and framing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MeasuredLengths {
    /// Complete encoded frame length in bytes.
    pub wire_bytes: u64,
    /// Complete length in bytes after replacing references and re-encoding.
    pub expanded_bytes: u64,
}

/// Optimality over the admitted planning universe.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Optimality {
    /// Exhaustion of all admissible choices proves the minimum.
    Optimal,
    /// A verified incumbent exists and the search did not prove its optimality.
    Feasible,
}

/// Frozen search metadata supplied to every render in one search.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanStatistics {
    /// Optimality status that the renderer must encode for this search.
    pub optimality: Optimality,
    /// Final number of charged states, including rejected and repeated choices.
    pub evaluations: u32,
}

/// Independent minima with other hard constraints held fixed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BudgetMinimums {
    /// Smallest measured wire length with the expanded and other limits fixed.
    pub wire_bytes: Option<u64>,
    /// Smallest measured expanded length with the wire and other limits fixed.
    pub expanded_bytes: Option<u64>,
}

/// The verified incumbent and the measurements used to choose it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectedPlan {
    /// Nonempty selection sorted by the bytewise fragment ID and representation.
    pub selections: Vec<Selection>,
    /// Exact lengths returned by the renderer for this selection and metadata.
    pub lengths: MeasuredLengths,
    /// Frozen statistics used in the encoded metadata.
    pub statistics: PlanStatistics,
    /// Proven lower bound for wire bytes over the admitted search universe.
    pub wire_lower_bound: u64,
    /// Independent minima from an exhausted search, if applicable.
    pub minimums: Option<BudgetMinimums>,
}

/// The disposition of the required packet request.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PlanOutcome {
    /// A complete plan fits all hard constraints.
    Selected(SelectedPlan),
    /// Complete discovery proved that qualified witnesses cannot cover the required claims.
    CoverageGap,
    /// Complete discovery and exhausted search proved that no packet fits.
    BudgetFailure(BudgetMinimums),
    /// No incumbent was found before the limit or in an incomplete discovery universe.
    SearchLimit,
}

/// API error for an invalid problem, bad measurement, or an interrupted plan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PlannerError {
    /// No claims were supplied, a demand was zero, or a label is invalid.
    InvalidClaim,
    /// A claim or fragment ID was repeated.
    DuplicateId,
    /// A fragment ID or issuer label is invalid.
    InvalidFragment,
    /// A support pair names a claim outside the request.
    UnknownClaim,
    /// A prerequisite names a fragment outside the admitted universe.
    UnknownPrerequisite,
    /// A dependency cycle is unsupported by independently verified evidence.
    UnsupportedCycle,
    /// A limit was zero or exceeds the published planner ceiling.
    InvalidLimit,
    /// The admitted input exceeds the planner's structural ceilings.
    InputLimit,
    /// Integer arithmetic exceeded its representable range.
    Overflow,
    /// The renderer could not supply a valid complete frame measurement.
    InvalidMeasurement,
    /// The host cancelled the operation or reached its work or time ceiling.
    Cancelled,
}

impl fmt::Display for PlannerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidClaim => "invalid required evidence claim",
            Self::DuplicateId => "duplicate claim or fragment ID",
            Self::InvalidFragment => "invalid evidence fragment or issuer ID",
            Self::UnknownClaim => "support names an unknown required claim",
            Self::UnknownPrerequisite => "prerequisite names an unadmitted fragment",
            Self::UnsupportedCycle => "unsupported evidence prerequisite cycle",
            Self::InvalidLimit => "invalid evidence planning limit",
            Self::InputLimit => "evidence planning input exceeds its limits",
            Self::Overflow => "evidence planning arithmetic overflow",
            Self::InvalidMeasurement => "invalid complete packet measurement",
            Self::Cancelled => "evidence planning operation cancelled",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for PlannerError {}

/// Plan using exact final-frame measurements with frozen search metadata.
///
/// `render` receives a structurally valid selection in bytewise order. It must
/// deterministically measure the complete wire and expanded encodings, even if
/// either length exceeds its cap. Return `None` for a violated nonbyte hard
/// constraint and a typed error when measurement cannot be trusted. The host
/// must independently revalidate authority and representation at emission.
///
/// # Errors
///
/// Returns an error for invalid input, limits, arithmetic, frame measurement,
/// or cancellation reported by the renderer. The evaluation ceiling is 65,536.
/// The input ceiling is 256 claims, 256 candidates, 16,384 total support and
/// prerequisite records, and 256 UTF-8 bytes per nonempty ID or issuer label.
/// Only authorized inputs and trusted issuer labels may be given to the solver.
pub fn plan(
    problem: PlanProblem,
    limits: PlannerLimits,
    render: impl FnMut(&[Selection], PlanStatistics) -> Result<Option<MeasuredLengths>, PlannerError>,
) -> Result<PlanOutcome, PlannerError> {
    plan_with_checkpoint(problem, limits, render, || Ok(()))
}

/// Plan with a host work or cancellation checkpoint during compilation and search.
///
/// The checkpoint is invoked before renderer calls and during CPU work. The
/// renderer owns cancellation during its own work. If the checkpoint or
/// renderer returns an error, the planner discards its incumbent.
///
/// # Errors
///
/// Returns the errors documented by [`plan`] and any errors returned by the
/// supplied checkpoint.
pub fn plan_with_checkpoint(
    mut problem: PlanProblem,
    limits: PlannerLimits,
    mut render: impl FnMut(
        &[Selection],
        PlanStatistics,
    ) -> Result<Option<MeasuredLengths>, PlannerError>,
    mut checkpoint: impl FnMut() -> Result<(), PlannerError>,
) -> Result<PlanOutcome, PlannerError> {
    checkpoint()?;
    if limits.wire_bytes == 0
        || limits.expanded_bytes == 0
        || !(1..=MAX_EVALUATIONS).contains(&limits.evaluations)
    {
        return Err(PlannerError::InvalidLimit);
    }
    let prepared = Prepared::new(&mut problem, &mut checkpoint)?;
    if !prepared.can_cover() {
        return Ok(if problem.discovery_complete {
            PlanOutcome::CoverageGap
        } else {
            PlanOutcome::SearchLimit
        });
    }
    let product = prepared.product(limits.evaluations);
    let exhaustive = product <= limits.evaluations;
    let statistics = PlanStatistics {
        optimality: if exhaustive {
            Optimality::Optimal
        } else {
            Optimality::Feasible
        },
        evaluations: product.min(limits.evaluations),
    };
    Search::new(&problem, &prepared, limits, statistics).run(&mut render, &mut checkpoint)
}

#[cfg(test)]
mod tests;
