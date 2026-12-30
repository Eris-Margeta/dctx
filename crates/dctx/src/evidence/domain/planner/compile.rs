// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Validate and compile admitted candidates, dependencies and issuer groups.

use std::collections::BTreeMap;

use super::{PlanProblem, PlannerError};

const MAX_CANDIDATES: usize = 256;
const MAX_CLAIMS: usize = 256;
const MAX_RELATIONS: usize = 16_384;
const MAX_LABEL_BYTES: usize = 256;
const BIT_WORDS: usize = MAX_CANDIDATES / u64::BITS as usize;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct BitSet([u64; BIT_WORDS]);

impl BitSet {
    pub(super) fn insert(&mut self, index: usize) {
        self.0[index / 64] |= 1 << (index % 64);
    }

    pub(super) fn contains(self, index: usize) -> bool {
        self.0[index / 64] & (1 << (index % 64)) != 0
    }

    pub(super) fn union(&mut self, other: Self) {
        for (word, added) in self.0.iter_mut().zip(other.0) {
            *word |= added;
        }
    }

    pub(super) fn includes(self, other: Self) -> bool {
        self.0
            .iter()
            .zip(other.0)
            .all(|(have, need)| have & need == need)
    }

    fn only_member(self) -> Option<usize> {
        let mut member = None;
        for (offset, word) in self.0.into_iter().enumerate() {
            if word == 0 {
                continue;
            }
            if member.is_some() || !word.is_power_of_two() {
                return None;
            }
            member = Some(offset * 64 + word.trailing_zeros() as usize);
        }
        member
    }
}

pub(super) struct Group {
    pub(super) claim: usize,
    providers: BitSet,
}

pub(super) struct Prepared {
    pub(super) demand: Vec<usize>,
    pub(super) closure: Vec<BitSet>,
    pub(super) components: Vec<Vec<usize>>,
    pub(super) supports: Vec<Vec<usize>>,
    pub(super) groups: Vec<Group>,
    reference_modes: Vec<usize>,
    pub(super) forced: BitSet,
    possible: bool,
}

impl Prepared {
    pub(super) fn new(
        problem: &mut PlanProblem,
        checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
    ) -> Result<Self, PlannerError> {
        validate(problem, checkpoint)?;
        problem
            .claims
            .sort_unstable_by(|left, right| left.id.cmp(&right.id));
        problem
            .candidates
            .sort_unstable_by(|left, right| left.id.cmp(&right.id));
        let claim_ids = id_indexes(problem.claims.iter().map(|claim| claim.id.as_str()))?;
        let fragment_ids = id_indexes(
            problem
                .candidates
                .iter()
                .map(|fragment| fragment.id.as_str()),
        )?;
        let mut closure = vec![BitSet::default(); problem.candidates.len()];
        let mut supports = vec![Vec::new(); problem.candidates.len()];
        let mut groups: Vec<Group> = Vec::new();
        let mut group_ids = BTreeMap::new();
        for (index, fragment) in problem.candidates.iter().enumerate() {
            checkpoint()?;
            for batch in fragment.prerequisites.chunks(256) {
                checkpoint()?;
                for id in batch {
                    closure[index].insert(
                        *fragment_ids
                            .get(id.as_str())
                            .ok_or(PlannerError::UnknownPrerequisite)?,
                    );
                }
            }
            for batch in fragment.supports.chunks(256) {
                checkpoint()?;
                for support in batch {
                    let claim = *claim_ids
                        .get(support.claim.as_str())
                        .ok_or(PlannerError::UnknownClaim)?;
                    let group = *group_ids
                        .entry((claim, support.group.as_str()))
                        .or_insert_with(|| {
                            groups.push(Group {
                                claim,
                                providers: BitSet::default(),
                            });
                            groups.len() - 1
                        });
                    groups[group].providers.insert(index);
                    supports[index].push(group);
                }
            }
            supports[index].sort_unstable();
            supports[index].dedup();
        }
        for middle in 0..closure.len() {
            checkpoint()?;
            let reachable = closure[middle];
            for row in &mut closure {
                if row.contains(middle) {
                    row.union(reachable);
                }
            }
        }
        let components = components(&closure, &supports, checkpoint)?;
        let reference_modes = components
            .iter()
            .map(|members| {
                members
                    .iter()
                    .filter(|&&index| problem.candidates[index].valid_reference)
                    .count()
            })
            .collect();
        for (index, row) in closure.iter_mut().enumerate() {
            row.insert(index);
        }
        let demand: Vec<_> = problem
            .claims
            .iter()
            .map(|claim| usize::from(claim.groups))
            .collect();
        let (possible, forced) = forced_fragments(&demand, &groups, &closure, checkpoint)?;
        Ok(Self {
            demand,
            closure,
            components,
            supports,
            groups,
            reference_modes,
            forced,
            possible,
        })
    }

    pub(super) fn can_cover(&self) -> bool {
        self.possible
    }

    pub(super) fn product(&self, ceiling: u32) -> u32 {
        // Above the ceiling only the fact that the product is too large matters.
        let sentinel = ceiling + 1;
        let mut product = 1u32;
        for (members, &references) in self.components.iter().zip(&self.reference_modes) {
            let optional = u32::from(!self.forced.contains(members[0]));
            // Shift by 17 already exceeds every permitted evaluation ceiling.
            let choices = (1 << references.min(17)) + optional;
            product = product.saturating_mul(choices).min(sentinel);
        }
        product
    }
}

fn validate(
    problem: &PlanProblem,
    checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
) -> Result<(), PlannerError> {
    if problem.claims.len() > MAX_CLAIMS || problem.candidates.len() > MAX_CANDIDATES {
        return Err(PlannerError::InputLimit);
    }
    let valid_label = |label: &str| !label.is_empty() && label.len() <= MAX_LABEL_BYTES;
    if problem.claims.is_empty()
        || problem
            .claims
            .iter()
            .any(|claim| !valid_label(&claim.id) || claim.groups == 0)
    {
        return Err(PlannerError::InvalidClaim);
    }
    let mut records = 0usize;
    for fragment in &problem.candidates {
        records = records
            .checked_add(fragment.supports.len())
            .and_then(|total| total.checked_add(fragment.prerequisites.len()))
            .ok_or(PlannerError::Overflow)?;
        if records > MAX_RELATIONS {
            return Err(PlannerError::InputLimit);
        }
        if !valid_label(&fragment.id) {
            return Err(PlannerError::InvalidFragment);
        }
        for batch in fragment.supports.chunks(256) {
            checkpoint()?;
            if batch
                .iter()
                .any(|support| !valid_label(&support.group) || !valid_label(&support.claim))
            {
                return Err(PlannerError::InvalidFragment);
            }
        }
        for batch in fragment.prerequisites.chunks(256) {
            checkpoint()?;
            if batch.iter().any(|id| !valid_label(id)) {
                return Err(PlannerError::InvalidFragment);
            }
        }
    }
    Ok(())
}

fn id_indexes<'a>(
    ids: impl Iterator<Item = &'a str>,
) -> Result<BTreeMap<&'a str, usize>, PlannerError> {
    let mut indexed = BTreeMap::new();
    for (index, id) in ids.enumerate() {
        if indexed.insert(id, index).is_some() {
            return Err(PlannerError::DuplicateId);
        }
    }
    Ok(indexed)
}

fn components(
    closure: &[BitSet],
    supports: &[Vec<usize>],
    checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
) -> Result<Vec<Vec<usize>>, PlannerError> {
    let mut assigned = BitSet::default();
    let mut components = Vec::new();
    for (index, &reachable) in closure.iter().enumerate() {
        checkpoint()?;
        if assigned.contains(index) {
            continue;
        }
        let mut members = vec![index];
        assigned.insert(index);
        if reachable.contains(index) {
            let grounded = supports
                .iter()
                .enumerate()
                .any(|(candidate, supplied)| reachable.contains(candidate) && !supplied.is_empty());
            if !grounded {
                return Err(PlannerError::UnsupportedCycle);
            }
            for (other, back) in closure.iter().enumerate().skip(index + 1) {
                if reachable.contains(other) && back.contains(index) {
                    members.push(other);
                    assigned.insert(other);
                }
            }
        }
        components.push(members);
    }
    Ok(components)
}

fn forced_fragments(
    demand: &[usize],
    groups: &[Group],
    closure: &[BitSet],
    checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
) -> Result<(bool, BitSet), PlannerError> {
    let mut available = vec![0; demand.len()];
    let mut exclusive = vec![vec![0; demand.len()]; closure.len()];
    for batch in groups.chunks(256) {
        checkpoint()?;
        for group in batch {
            available[group.claim] += 1;
            if let Some(owner) = group.providers.only_member() {
                exclusive[owner][group.claim] += 1;
            }
        }
    }
    if available
        .iter()
        .zip(demand)
        .any(|(count, needed)| count < needed)
    {
        return Ok((false, BitSet::default()));
    }
    let mut forced = BitSet::default();
    for (index, lost) in exclusive.iter().enumerate() {
        checkpoint()?;
        if lost
            .iter()
            .zip(&available)
            .zip(demand)
            .any(|((&lost, &available), &demand)| available - lost < demand)
        {
            forced.union(closure[index]);
        }
    }
    Ok((true, forced))
}
