// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali

use super::*;

fn fragment(id: &str, group: &str, claims: &[&str], prerequisites: &[&str]) -> FragmentCandidate {
    FragmentCandidate {
        id: id.into(),
        supports: claims
            .iter()
            .map(|claim| IssuerSupport {
                claim: (*claim).into(),
                group: group.into(),
            })
            .collect(),
        prerequisites: prerequisites.iter().map(|id| (*id).into()).collect(),
        valid_reference: false,
        estimated_full_bytes: 1,
    }
}

fn problem(claims: &[(&str, u16)], candidates: Vec<FragmentCandidate>) -> PlanProblem {
    PlanProblem {
        claims: claims
            .iter()
            .map(|&(id, groups)| ClaimDemand {
                id: id.into(),
                groups,
            })
            .collect(),
        candidates,
        discovery_complete: true,
    }
}

fn limits(wire_bytes: u64, expanded_bytes: u64, evaluations: u32) -> PlannerLimits {
    PlannerLimits {
        wire_bytes,
        expanded_bytes,
        evaluations,
    }
}

fn selected(outcome: PlanOutcome) -> SelectedPlan {
    if let PlanOutcome::Selected(plan) = outcome {
        return plan;
    }
    panic!("expected a selected plan, got {outcome:?}");
}

fn measure(wire_bytes: u64, expanded_bytes: u64) -> RenderResult {
    Ok(Some(MeasuredLengths {
        wire_bytes,
        expanded_bytes,
    }))
}

// The planning examples in docs/design/evidence-v1/vectors.json. Keep all
// bounded and unbounded vectors here so they run in the pure Rust unit suite.
struct Case {
    name: &'static str,
    wire: u64,
    expanded: u64,
    evaluations: u32,
    references: &'static str,
    invalid: &'static str,
    expected: Expected,
}

#[derive(Debug)]
enum Expected {
    Selected(Optimality, u64, u64, &'static [&'static str]),
    CoverageGap,
    Budget,
    SearchLimit,
}

fn check_vectors(base: u64, source: &PlanProblem, costs: &[(u64, u64)], cases: &[Case]) {
    for case in cases {
        let mut input = source.clone();
        input.candidates.retain(|candidate| {
            !case.invalid.contains(&candidate.id)
                && !candidate
                    .prerequisites
                    .iter()
                    .any(|id| case.invalid.contains(id))
        });
        for candidate in &mut input.candidates {
            candidate.valid_reference = case.references.contains(&candidate.id);
        }
        let outcome = plan(
            input,
            limits(case.wire, case.expanded, case.evaluations),
            |choices, _| {
                let mut wire = base;
                let mut expanded = base;
                for choice in choices {
                    let index = usize::from(choice.id.as_bytes()[0] - b'A');
                    let (full, reference) = costs[index];
                    wire += match choice.mode {
                        Representation::Full => full,
                        Representation::Reference => reference,
                    };
                    expanded += full;
                }
                measure(wire, expanded)
            },
        )
        .unwrap();
        match (&case.expected, &outcome) {
            (Expected::CoverageGap, PlanOutcome::CoverageGap)
            | (Expected::Budget, PlanOutcome::BudgetFailure(_))
            | (Expected::SearchLimit, PlanOutcome::SearchLimit) => {}
            (Expected::Selected(status, wire, expanded, ids), PlanOutcome::Selected(plan)) => {
                let chosen: Vec<_> = plan
                    .selections
                    .iter()
                    .map(|choice| {
                        let mode = match choice.mode {
                            Representation::Full => "full",
                            Representation::Reference => "ref",
                        };
                        format!("{}/{mode}", choice.id)
                    })
                    .collect();
                assert_eq!(
                    (*status, *wire, *expanded),
                    (
                        plan.statistics.optimality,
                        plan.lengths.wire_bytes,
                        plan.lengths.expanded_bytes
                    ),
                    "{}",
                    case.name
                );
                assert_eq!(chosen, *ids, "{}", case.name);
            }
            _ => panic!(
                "{} expected {:?}, got {outcome:?}",
                case.name, case.expected
            ),
        }
    }
}

#[test]
fn published_cover_vectors() {
    use Expected::{Budget, CoverageGap, SearchLimit, Selected};
    use Optimality::{Feasible, Optimal};
    let entry = problem(
        &[("entry", 1), ("binding", 1), ("test", 1)],
        vec![
            fragment("A", "lib", &["entry"], &[]),
            fragment("B", "lib", &["binding"], &[]),
            fragment("C", "lib", &["entry", "binding"], &["D"]),
            fragment("D", "config", &[], &[]),
            fragment("E", "tests", &["test"], &[]),
        ],
    );
    check_vectors(
        20,
        &entry,
        &[(52, 9), (44, 9), (81, 9), (25, 9), (39, 9)],
        &[
            Case {
                name: "cold-fit",
                wire: 155,
                expanded: 155,
                evaluations: 100,
                references: "",
                invalid: "",
                expected: Selected(Optimal, 155, 155, &["A/full", "B/full", "E/full"]),
            },
            Case {
                name: "one-short",
                wire: 154,
                expanded: 500,
                evaluations: 100,
                references: "",
                invalid: "",
                expected: Budget,
            },
            Case {
                name: "cold-small",
                wire: 105,
                expanded: 500,
                evaluations: 100,
                references: "",
                invalid: "",
                expected: Budget,
            },
            Case {
                name: "warm",
                wire: 105,
                expanded: 155,
                evaluations: 100,
                references: "AB",
                invalid: "",
                expected: Selected(Optimal, 77, 155, &["A/ref", "B/ref", "E/full"]),
            },
            Case {
                name: "expanded-small",
                wire: 105,
                expanded: 150,
                evaluations: 100,
                references: "AB",
                invalid: "",
                expected: Budget,
            },
            Case {
                name: "missing-test",
                wire: 500,
                expanded: 500,
                evaluations: 100,
                references: "",
                invalid: "E",
                expected: CoverageGap,
            },
            Case {
                name: "alternative",
                wire: 500,
                expanded: 500,
                evaluations: 100,
                references: "",
                invalid: "B",
                expected: Selected(Optimal, 165, 165, &["C/full", "D/full", "E/full"]),
            },
            Case {
                name: "dependency-denied",
                wire: 500,
                expanded: 500,
                evaluations: 100,
                references: "",
                invalid: "BD",
                expected: CoverageGap,
            },
            Case {
                name: "search-cut",
                wire: 500,
                expanded: 500,
                evaluations: 4,
                references: "",
                invalid: "",
                expected: SearchLimit,
            },
            Case {
                name: "incumbent",
                wire: 500,
                expanded: 500,
                evaluations: 8,
                references: "",
                invalid: "",
                expected: Selected(Feasible, 165, 165, &["C/full", "D/full", "E/full"]),
            },
        ],
    );
    let result = problem(
        &[("result", 2)],
        vec![
            fragment("A", "first", &["result"], &[]),
            fragment("B", "first", &["result"], &[]),
            fragment("C", "second", &["result"], &[]),
        ],
    );
    check_vectors(
        5,
        &result,
        &[(4, 9), (4, 9), (23, 9)],
        &[
            Case {
                name: "tie-and-long-reference",
                wire: 40,
                expanded: 40,
                evaluations: 100,
                references: "ABC",
                invalid: "",
                expected: Selected(Optimal, 18, 32, &["A/full", "C/ref"]),
            },
            Case {
                name: "duplicate-issuer",
                wire: 99,
                expanded: 99,
                evaluations: 100,
                references: "",
                invalid: "C",
                expected: CoverageGap,
            },
        ],
    );
}

#[test]
fn required_candidates_are_forced_before_enumeration() {
    let mut claims = Vec::new();
    let mut fragments = Vec::new();
    for index in 0..64 {
        let claim = format!("claim-{index:02}");
        fragments.push(fragment(
            &format!("fragment-{index:02}"),
            "issuer",
            &[&claim],
            &[],
        ));
        claims.push(ClaimDemand {
            id: claim,
            groups: 1,
        });
    }
    fragments.reverse();
    let source = PlanProblem {
        claims,
        candidates: fragments,
        discovery_complete: true,
    };
    let result = plan(source, limits(128, 128, 1), |chosen, statistics| {
        assert_eq!(chosen.len(), 64);
        assert_eq!(chosen[0].id, "fragment-00");
        assert_eq!(chosen[63].id, "fragment-63");
        assert_eq!(
            statistics,
            PlanStatistics {
                optimality: Optimality::Optimal,
                evaluations: 1
            }
        );
        measure(128, 128)
    })
    .unwrap();
    assert_eq!(selected(result).wire_lower_bound, 128);
}

#[test]
fn exact_search_uses_nonadditive_final_render_and_utf8_order() {
    let input = problem(
        &[("a", 1)],
        vec![
            fragment("é", "g", &["a"], &[]),
            fragment("z", "g", &["a"], &[]),
            fragment("東京", "h", &[], &[]),
            fragment("b", "i", &[], &[]),
        ],
    );
    let mut seen = Vec::new();
    let plan = selected(
        plan(input, limits(50, 50, 16), |chosen, stats| {
            assert_eq!(
                stats,
                PlanStatistics {
                    optimality: Optimality::Optimal,
                    evaluations: 16
                }
            );
            let ids: Vec<_> = chosen.iter().map(|row| row.id.as_str()).collect();
            seen.push(chosen.len());
            match ids.as_slice() {
                ["z", "東京"] | ["é", "東京"] => measure(5, 6),
                ["z"] | ["é"] => measure(11, 12),
                _ => measure(20, 20),
            }
        })
        .unwrap(),
    );
    assert_eq!(
        plan.selections
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        ["z", "東京"]
    );
    assert_eq!(seen.len(), 12);
    assert_eq!(
        plan.minimums.unwrap(),
        BudgetMinimums {
            wire_bytes: Some(5),
            expanded_bytes: Some(6)
        }
    );
}

#[test]
fn cycles_are_atomic_and_unsupported_cycles_are_rejected() {
    let input = problem(
        &[("a", 1)],
        vec![
            fragment("A", "group", &["a"], &["B"]),
            fragment("B", "group", &[], &["A"]),
        ],
    );
    let output = plan(input, limits(30, 30, 1), |chosen, _| {
        assert_eq!(
            chosen.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["A", "B"]
        );
        measure(20, 20)
    })
    .unwrap();
    assert_eq!(selected(output).selections.len(), 2);
    let input = problem(
        &[("a", 1)],
        vec![
            fragment("a", "g", &["a"], &[]),
            fragment("b", "g", &[], &["b"]),
        ],
    );
    assert_eq!(
        plan(input, limits(30, 30, 1), |_, _| unreachable!()),
        Err(PlannerError::UnsupportedCycle)
    );
}

#[test]
fn coverage_and_budget_refusals_respect_discovery() {
    let mut input = problem(&[("a", 2)], vec![fragment("A", "first", &["a", "a"], &[])]);
    assert_eq!(
        plan(input.clone(), limits(1, 1, 1), |_, _| unreachable!()).unwrap(),
        PlanOutcome::CoverageGap
    );
    input.discovery_complete = false;
    assert_eq!(
        plan(input, limits(1, 1, 1), |_, _| unreachable!()).unwrap(),
        PlanOutcome::SearchLimit
    );
    let mut input = problem(&[("a", 1)], vec![fragment("A", "first", &["a"], &[])]);
    assert_eq!(
        plan(input.clone(), limits(9, 10, 1), |_, _| measure(10, 10)).unwrap(),
        PlanOutcome::BudgetFailure(BudgetMinimums {
            wire_bytes: Some(10),
            expanded_bytes: None
        })
    );
    input.discovery_complete = false;
    assert_eq!(
        plan(input, limits(9, 9, 1), |_, _| measure(10, 10)).unwrap(),
        PlanOutcome::SearchLimit
    );
}

#[test]
fn independent_budget_minima_hold_other_bounds_fixed() {
    let input = problem(
        &[("a", 1)],
        vec![
            fragment("A", "g", &["a"], &[]),
            fragment("B", "g", &["a"], &[]),
        ],
    );
    let result = plan(input, limits(10, 10, 4), |chosen, _| {
        match chosen
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["A"] => measure(7, 18),
            ["B"] => measure(15, 6),
            _ => Ok(None),
        }
    })
    .unwrap();
    assert_eq!(
        result,
        PlanOutcome::BudgetFailure(BudgetMinimums {
            wire_bytes: Some(15),
            expanded_bytes: Some(18)
        })
    );
}

#[test]
fn malformed_inputs_never_call_the_renderer() {
    let input = problem(&[("a", 1)], vec![fragment("A", "g", &["a"], &["missing"])]);
    assert_eq!(
        plan(input, limits(10, 10, 1), |_, _| unreachable!()),
        Err(PlannerError::UnknownPrerequisite)
    );
    let input = problem(&[("a", 1)], vec![fragment("A", "g", &["missing"], &[])]);
    assert_eq!(
        plan(input, limits(10, 10, 1), |_, _| unreachable!()),
        Err(PlannerError::UnknownClaim)
    );
    let input = problem(&[("a", 1), ("a", 2)], vec![]);
    assert_eq!(
        plan(input, limits(10, 10, 1), |_, _| unreachable!()),
        Err(PlannerError::DuplicateId)
    );
    let input = problem(&[("a", 0)], vec![]);
    assert_eq!(
        plan(input, limits(10, 10, 1), |_, _| unreachable!()),
        Err(PlannerError::InvalidClaim)
    );
    let input = problem(&[], vec![]);
    assert_eq!(
        plan(input, limits(10, 10, 0), |_, _| unreachable!()),
        Err(PlannerError::InvalidLimit)
    );
}

#[test]
fn bounded_search_seeds_and_freezes_metadata_before_rendering() {
    let fragments = (0..100)
        .map(|index| {
            let mut candidate = fragment(&format!("{index:03}"), "issuer", &["claim"], &[]);
            candidate.estimated_full_bytes = if index == 0 { 1 } else { u64::MAX };
            candidate
        })
        .collect();
    let input = problem(&[("claim", 1)], fragments);
    let output = plan(input, limits(10, 10, 12), |chosen, statistics| {
        assert_eq!(
            statistics,
            PlanStatistics {
                optimality: Optimality::Feasible,
                evaluations: 12
            }
        );
        if chosen.len() == 1 && chosen[0].id == "000" {
            measure(10, 10)
        } else {
            measure(u64::MAX, u64::MAX)
        }
    })
    .unwrap();
    let output = selected(output);
    assert_eq!(output.selections[0].id, "000");
    assert_eq!(output.wire_lower_bound, 0);
    assert!(output.minimums.is_none());
}

#[test]
fn cancellation_after_an_incumbent_is_an_error() {
    use std::cell::Cell;
    let called = Cell::new(false);
    let input = problem(&[("a", 1)], vec![fragment("A", "g", &["a"], &[])]);
    let outcome = plan_with_checkpoint(
        input,
        limits(10, 10, 1),
        |_, _| {
            called.set(true);
            measure(10, 10)
        },
        || {
            if called.get() {
                Err(PlannerError::Cancelled)
            } else {
                Ok(())
            }
        },
    );
    assert_eq!(outcome, Err(PlannerError::Cancelled));
}

#[test]
fn cutoff_reference_incumbent_requires_measured_savings() {
    use std::cell::Cell;
    let source = problem(
        &[("claim", 1)],
        (0..30)
            .map(|index| {
                let mut candidate = fragment(&format!("{index:03}"), "issuer", &["claim"], &[]);
                candidate.valid_reference = index == 0;
                candidate
            })
            .collect(),
    );
    for (full_known, expected) in [(true, Some(Representation::Reference)), (false, None)] {
        let reference_seen = Cell::new(false);
        let pair_measured = Cell::new(false);
        let outcome = plan(source.clone(), limits(10, 30, 24), |chosen, statistics| {
            assert_eq!(
                statistics,
                PlanStatistics {
                    optimality: Optimality::Feasible,
                    evaluations: 24
                }
            );
            if chosen.len() != 1 || chosen[0].id != "000" {
                return measure(40, 40);
            }
            if chosen[0].mode == Representation::Reference {
                reference_seen.set(true);
                return measure(10, 30);
            }
            if reference_seen.get() {
                pair_measured.set(true);
            }
            if full_known {
                measure(30, 30)
            } else {
                Ok(None)
            }
        })
        .unwrap();
        assert!(reference_seen.get() && pair_measured.get());
        if let Some(expected) = expected {
            assert_eq!(selected(outcome).selections[0].mode, expected);
        } else {
            assert_eq!(outcome, PlanOutcome::SearchLimit);
        }
    }
}
