// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Enumerate, fully measure and rank prerequisite-closed selections.

use super::compile::{BitSet, Prepared};
use super::{
    BudgetMinimums, MeasuredLengths, Optimality, PlanOutcome, PlanProblem, PlanStatistics,
    PlannerError, PlannerLimits, RenderResult, Representation, SelectedPlan, Selection,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Choice {
    Skip,
    Full,
    Reference,
}

struct Enumeration {
    choices: Vec<Choice>,
}

impl Enumeration {
    fn new(problem: &PlanProblem, prepared: &Prepared, forced: BitSet) -> Self {
        let mut choices = vec![Choice::Skip; problem.candidates.len()];
        for members in &prepared.components {
            if forced.contains(members[0]) {
                set_component(&mut choices, members, Choice::Full);
            }
        }
        Self { choices }
    }

    fn advance(&mut self, problem: &PlanProblem, prepared: &Prepared, forced: BitSet) {
        for members in prepared.components.iter().rev() {
            if self.choices[members[0]] == Choice::Skip {
                set_component(&mut self.choices, members, Choice::Full);
                return;
            }
            for &index in members.iter().rev() {
                if problem.candidates[index].valid_reference {
                    if self.choices[index] == Choice::Full {
                        self.choices[index] = Choice::Reference;
                        return;
                    }
                    self.choices[index] = Choice::Full;
                }
            }
            if !forced.contains(members[0]) {
                set_component(&mut self.choices, members, Choice::Skip);
            }
        }
    }
}

fn set_component(choices: &mut [Choice], members: &[usize], choice: Choice) {
    for &index in members {
        choices[index] = choice;
    }
}

struct Coverage {
    seen: Vec<bool>,
    counts: Vec<usize>,
}

impl Coverage {
    fn new(prepared: &Prepared) -> Self {
        Self {
            seen: vec![false; prepared.groups.len()],
            counts: vec![0; prepared.demand.len()],
        }
    }

    fn score(
        &mut self,
        prepared: &Prepared,
        selected: BitSet,
        checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
    ) -> Result<usize, PlannerError> {
        self.seen.fill(false);
        self.counts.fill(0);
        for (index, supplied) in prepared.supports.iter().enumerate() {
            if !selected.contains(index) {
                continue;
            }
            for batch in supplied.chunks(256) {
                checkpoint()?;
                for &group in batch {
                    if !self.seen[group] {
                        self.seen[group] = true;
                        self.counts[prepared.groups[group].claim] += 1;
                    }
                }
            }
        }
        Ok(self
            .counts
            .iter()
            .zip(&prepared.demand)
            .map(|(&count, &required)| count.min(required))
            .sum())
    }
}

struct Score {
    lengths: MeasuredLengths,
    selections: Vec<Selection>,
}

impl Score {
    fn key(&self) -> (u64, u64, usize, &[Selection]) {
        (
            self.lengths.wire_bytes,
            self.lengths.expanded_bytes,
            self.selections.len(),
            &self.selections,
        )
    }
}

pub(super) struct Search<'a> {
    problem: &'a PlanProblem,
    prepared: &'a Prepared,
    limits: PlannerLimits,
    statistics: PlanStatistics,
    visited: u32,
    required_groups: usize,
    coverage: Coverage,
    best: Option<(Score, Vec<Choice>)>,
    minimums: BudgetMinimums,
}

impl<'a> Search<'a> {
    pub(super) fn new(
        problem: &'a PlanProblem,
        prepared: &'a Prepared,
        limits: PlannerLimits,
        statistics: PlanStatistics,
    ) -> Self {
        Self {
            problem,
            prepared,
            limits,
            statistics,
            visited: 0,
            required_groups: prepared.demand.iter().sum(),
            coverage: Coverage::new(prepared),
            best: None,
            minimums: BudgetMinimums::default(),
        }
    }

    pub(super) fn run(
        mut self,
        render: &mut impl FnMut(&[Selection], PlanStatistics) -> RenderResult,
        checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
    ) -> Result<PlanOutcome, PlannerError> {
        let exhaustive = self.statistics.optimality == Optimality::Optimal;
        let ceiling = self.statistics.evaluations;
        // Tight evaluation ceilings use a stable prefix before allocating seed work.
        let tiny_bounded = !exhaustive && ceiling <= 8;
        let forced = if tiny_bounded {
            BitSet::default()
        } else {
            self.prepared.forced
        };
        if !exhaustive && !tiny_bounded {
            self.seed_and_improve(render, checkpoint)?;
        }
        let mut enumeration = Enumeration::new(self.problem, self.prepared, forced);
        while self.visited < ceiling {
            self.inspect(&enumeration.choices, ceiling, render, checkpoint)?;
            enumeration.advance(self.problem, self.prepared, forced);
        }
        checkpoint()?;
        Ok(match self.best {
            Some((score, _)) => PlanOutcome::Selected(SelectedPlan {
                selections: score.selections,
                lengths: score.lengths,
                statistics: self.statistics,
                wire_lower_bound: if exhaustive {
                    score.lengths.wire_bytes
                } else {
                    0
                },
                minimums: exhaustive.then_some(self.minimums),
            }),
            None if exhaustive && self.problem.discovery_complete => {
                PlanOutcome::BudgetFailure(self.minimums)
            }
            None => PlanOutcome::SearchLimit,
        })
    }

    fn inspect(
        &mut self,
        choices: &[Choice],
        ceiling: u32,
        render: &mut impl FnMut(&[Selection], PlanStatistics) -> RenderResult,
        checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
    ) -> Result<(), PlannerError> {
        checkpoint()?;
        self.visited += 1;
        let mut selected = BitSet::default();
        for (index, &choice) in choices.iter().enumerate() {
            if choice != Choice::Skip {
                selected.insert(index);
            }
        }
        if self
            .prepared
            .closure
            .iter()
            .enumerate()
            .any(|(index, &need)| selected.contains(index) && !selected.includes(need))
            || self.coverage.score(self.prepared, selected, checkpoint)? < self.required_groups
        {
            return Ok(());
        }
        let selections: Vec<_> = choices
            .iter()
            .zip(&self.problem.candidates)
            .filter_map(|(&choice, candidate)| {
                let mode = match choice {
                    Choice::Skip => return None,
                    Choice::Full => Representation::Full,
                    Choice::Reference => Representation::Reference,
                };
                Some(Selection {
                    id: candidate.id.clone(),
                    mode,
                })
            })
            .collect();
        let Some(lengths) = self.measure(&selections, render, checkpoint)? else {
            return Ok(());
        };
        let wire_fits = lengths.wire_bytes <= self.limits.wire_bytes;
        let expanded_fits = lengths.expanded_bytes <= self.limits.expanded_bytes;
        if expanded_fits {
            update_minimum(&mut self.minimums.wire_bytes, lengths.wire_bytes);
        }
        if wire_fits {
            update_minimum(&mut self.minimums.expanded_bytes, lengths.expanded_bytes);
        }
        if wire_fits && expanded_fits {
            let mut score = Score {
                lengths,
                selections,
            };
            if self
                .best
                .as_ref()
                .is_none_or(|(best, _)| score.key() < best.key())
                && (self.statistics.optimality == Optimality::Optimal
                    || self.references_save_bytes(&mut score, ceiling, render, checkpoint)?)
            {
                self.best = Some((score, choices.to_vec()));
            }
        }
        Ok(())
    }

    fn measure(
        &self,
        selections: &[Selection],
        render: &mut impl FnMut(&[Selection], PlanStatistics) -> RenderResult,
        checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
    ) -> RenderResult {
        checkpoint()?;
        let measured = render(selections, self.statistics)?;
        if measured.is_some_and(|lengths| lengths.wire_bytes == 0 || lengths.expanded_bytes == 0) {
            return Err(PlannerError::InvalidMeasurement);
        }
        Ok(measured)
    }

    fn references_save_bytes(
        &mut self,
        score: &mut Score,
        ceiling: u32,
        render: &mut impl FnMut(&[Selection], PlanStatistics) -> RenderResult,
        checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
    ) -> Result<bool, PlannerError> {
        let references = score
            .selections
            .iter()
            .filter(|item| item.mode == Representation::Reference)
            .count();
        if references > (ceiling - self.visited) as usize {
            return Ok(false);
        }
        // Unlike exact search, a cutoff might never visit the full alternatives.
        // Charge explicit paired measurements before accepting a reference incumbent.
        for index in 0..score.selections.len() {
            if score.selections[index].mode == Representation::Full {
                continue;
            }
            score.selections[index].mode = Representation::Full;
            self.visited += 1;
            let full = self.measure(&score.selections, render, checkpoint)?;
            score.selections[index].mode = Representation::Reference;
            if full.is_none_or(|full| {
                (full.wire_bytes, full.expanded_bytes)
                    <= (score.lengths.wire_bytes, score.lengths.expanded_bytes)
            }) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn seed_and_improve(
        &mut self,
        render: &mut impl FnMut(&[Selection], PlanStatistics) -> RenderResult,
        checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
    ) -> Result<(), PlannerError> {
        let seed_ceiling = self.statistics.evaluations / 4;
        let full = vec![Choice::Full; self.problem.candidates.len()];
        self.inspect(&full, seed_ceiling, render, checkpoint)?;
        let greedy = self.greedy(checkpoint)?;
        self.inspect(&greedy, seed_ceiling, render, checkpoint)?;
        for seed in [greedy, full] {
            if self.visited >= seed_ceiling {
                return Ok(());
            }
            let mut reference = seed;
            for (choice, candidate) in reference.iter_mut().zip(&self.problem.candidates) {
                if *choice == Choice::Full && candidate.valid_reference {
                    *choice = Choice::Reference;
                }
            }
            if reference.contains(&Choice::Reference) {
                self.inspect(&reference, seed_ceiling, render, checkpoint)?;
            };
        }
        for members in &self.prepared.components {
            if self.visited >= seed_ceiling {
                break;
            }
            let Some((_, choices)) = &self.best else {
                break;
            };
            let mut trial = choices.clone();
            let leader = members[0];
            if trial[leader] == Choice::Skip || self.prepared.forced.contains(leader) {
                continue;
            }
            set_component(&mut trial, members, Choice::Skip);
            self.inspect(&trial, seed_ceiling, render, checkpoint)?;
            for alternatives in &self.prepared.components {
                if self.visited >= seed_ceiling {
                    break;
                }
                let other = alternatives[0];
                if other != leader && trial[other] == Choice::Skip {
                    let mut swapped = trial.clone();
                    self.add_full(&mut swapped, self.prepared.closure[other]);
                    self.inspect(&swapped, seed_ceiling, render, checkpoint)?;
                }
            }
        }
        Ok(())
    }

    fn add_full(&self, choices: &mut [Choice], additional: BitSet) {
        for (index, choice) in choices.iter_mut().enumerate() {
            if additional.contains(index) && *choice == Choice::Skip {
                *choice = Choice::Full;
            }
        }
    }

    fn greedy(
        &mut self,
        checkpoint: &mut impl FnMut() -> Result<(), PlannerError>,
    ) -> Result<Vec<Choice>, PlannerError> {
        let mut chosen = self.prepared.forced;
        let mut score = self.coverage.score(self.prepared, chosen, checkpoint)?;
        while score < self.required_groups {
            let mut best: Option<(BitSet, usize, u128)> = None;
            for (index, &closure) in self.prepared.closure.iter().enumerate() {
                checkpoint()?;
                if chosen.contains(index) {
                    continue;
                }
                let mut proposed = chosen;
                proposed.union(closure);
                let gained = self.coverage.score(self.prepared, proposed, checkpoint)? - score;
                if gained == 0 {
                    continue;
                }
                // 256 u64-sized hints and 16,384 groups fit in the u128 ratio products.
                let bytes = self
                    .problem
                    .candidates
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| proposed.contains(*index) && !chosen.contains(*index))
                    .map(|(_, item)| u128::from(item.estimated_full_bytes))
                    .sum::<u128>()
                    .max(1);
                if best.is_none_or(|(_, old_gain, old_bytes)| {
                    (gained as u128) * old_bytes > (old_gain as u128) * bytes
                }) {
                    best = Some((proposed, gained, bytes));
                }
            }
            let Some((proposed, gained, _)) = best else {
                break;
            };
            chosen = proposed;
            score += gained;
        }
        let mut choices = vec![Choice::Skip; self.problem.candidates.len()];
        self.add_full(&mut choices, chosen);
        Ok(choices)
    }
}

fn update_minimum(minimum: &mut Option<u64>, proposed: u64) {
    *minimum = Some(minimum.map_or(proposed, |old| old.min(proposed)));
}
