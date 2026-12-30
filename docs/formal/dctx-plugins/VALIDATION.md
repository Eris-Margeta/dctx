<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Plugin model validation report

Observed remote TLC results for the models and configurations in this directory.
The PP1–PP10 models are checked separately from native platform qualification.
Detailed per-case inputs are listed in the local suite manifest.

Completed 2026-10-16 at 10:54 UTC using the following command:

```sh
sh docs/formal/dctx-plugins/check.sh
```

Exit status: **0**. TLC 2.19 (08 August 2024, revision 5a47802), Java 21 on
a Linux VM. The nonempty-check predicate also returned zero.

```text
PASS PP1-PP10: 8 baselines, 59 mutants, 37 reachability witnesses; 104 total
```

| Baseline | Distinct states | Complete graph depth |
|---|---:|---:|
| Authority | 15,155 | 10 |
| Receipts | 32,940 | 14 |
| Lifecycle, including PP8 temporal check | 2,440 | 15 |
| Isolation | 140 | 5 |
| Resources | 118 | 5 |
| Install | 1,426,900 | 32 |
| Hooks | 3,496 | 6 |
| LifecycleUnreapable, safety only | 2,440 | 15 |

Every baseline exhausted its queue. All 58 safety mutants violated their
named property; the heartbeat-progress mutant produced the expected temporal
counterexample. All 37 unmutated `Never*` assertions produced reachable-state
witnesses. The per-case mapping is [suite.tsv](suite.tsv); mutation descriptions
and baseline links are in [MUTATIONS.md](MUTATIONS.md).

VM evidence directory (remote, not a local checkout path):

```text
<evidence-directory>/docs/formal/dctx-plugins/.runs/<run-id>
```

It contains `results.tsv`, `sha256.txt`, Java/settings records and the full
TLC log for every configuration, including every counterexample. No `--pull`
was used. The remote wrapper reported that its optional external state log was
not writable in the worker sandbox; this did not affect the command's zero
exit or these owned evidence files.

Two earlier attempts stopped in Install before completing the suite: a mixed
string/numeric sentinel and a partial-map lookup in an action guard were model
encoding errors. Both were corrected before this complete run. No unchanged
suite rerun was performed, and no cargo command was run locally or remotely.

This receipt proves the bounded checks described in [README.md](README.md),
not implementation refinement, cryptographic correctness or native confinement.
