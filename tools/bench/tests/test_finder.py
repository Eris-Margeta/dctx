# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Recheck the public experiments offline without model weights or network access."""
import itertools
import json
from pathlib import Path
import sys
import unittest

BENCH = Path(__file__).resolve().parents[1]
ROOT = BENCH.parents[1]
SAMPLES = ROOT / "docs/research/finder-v1"
sys.path.insert(0, str(BENCH))
import agent_score
from find_compare import aggregate, sha


def read(name):
    return json.loads((SAMPLES / (name + ".json")).read_text())


class Samples(unittest.TestCase):
    def matrix(self, sample, tasks, arms, blocks, warm):
        rows = sample["rows"]
        self.assertCountEqual(((r["block"], r["task"], r["arm"]) for r in rows),
                              itertools.product(range(blocks), range(tasks), arms))
        for r in rows:
            self.assertEqual(len(r["ns"]), 1 + warm)
            self.assertTrue(all(type(t) is int and t > 0 for t in r["ns"]))
        self.assertEqual(sample["summary"], aggregate(rows))
        pin = json.loads((ROOT / "docs/research/real-v1/macos.json").read_text())
        self.assertEqual(sample["inputs"]["trees"], {k: v["sha256"] for k, v in pin["trees"].items()})

    def test_candidate_lookup_replay(self):
        trial = read("rehearsal")
        base = ["rg", "cli", "stream", "rg1"]
        self.matrix(trial["mac10"], 10, base, 5, 5)
        self.matrix(trial["mac30"], 30, base + ["facts", "signature"], 3, 3)
        for sample in ("mac10", "mac30"):
            for tool in ("dctx", "rg"):
                self.assertEqual(trial[sample]["inputs"][tool], trial["sol"]["tools"][tool])

    def test_paired_blocks(self):
        names = {"mac-a", "mac-b", "mac-c", "linux-a", "linux-b", "linux-c", "linux-d", "linux-e"}
        for series in ("fleet", "validation", "policy", "rules"):
            fleet = read(series)
            self.assertEqual(set(fleet), names)
            for name, records in fleet.items():
                expected = {"final10", "final30"}
                if series == "fleet":
                    expected.update(("prior10", "prior30"))
                    if name in ("mac-b", "mac-c"):
                        expected.update(("mismatch10", "mismatch30"))
                self.assertEqual(set(records), expected)
                for key, sample in records.items():
                    with self.subTest(series=series, host=name, key=key):
                        large = key.endswith("30")
                        arms = ["rg", "cli", "stream"]
                        if not large:
                            arms.append("signature")
                        if key != "prior10":
                            arms.append("rg1")
                        if series != "fleet" and large:
                            arms.append("facts")
                        rev = {"validation": "5709469", "policy": "667db40", "rules": "2d585c8"}.get(
                            series, "d895a17" if key.startswith("final") else "b0b7942")
                        self.assertIn(rev, sample["inputs"]["dctx"]["version"])
                        self.matrix(sample, 30 if large else 10, arms, 3 if large else 5, 3 if large else 5)

    def test_steps(self):
        stages = read("stages")
        self.assertEqual(set(stages), set("1234567"))
        for step in stages:
            self.matrix(stages[step], 10, ["cli", "rg", "stream", "signature", "rg1"][:min(5, int(step)+1)],
                        5, 5)

    def test_agent_cost_and_acceptance(self):
        data = read("agent")
        fixture, rows = data["fixture"], data["rows"]
        self.assertEqual(fixture["plan"], sha(BENCH / "agent-plan.md"))
        self.assertEqual(len(set(map(tuple, fixture["tasks"]))), 30)
        self.assertEqual(len(fixture["counts"]), 30)
        expected = [(i, repeat, arm) for i in range(30) for repeat in range(3)
                    for arm in agent_score.ARMS[repeat:] + agent_score.ARMS[:repeat]]
        self.assertEqual([(r["task"], r["repeat"], r["arm"]) for r in rows], expected)
        self.assertEqual(agent_score.report(rows, fixture["tasks"]), data["summary"])
        for i in range(0, len(rows), 3):
            trial = {row["arm"]: row for row in rows[i:i+3]}
            self.assertEqual(trial["rg"]["bytes"], trial["stream"]["bytes"])
            self.assertTrue(all(0 <= r["tool_ns"] <= r["elapsed_ns"] for r in trial.values()))
        with self.assertRaises(ValueError):
            agent_score.report(rows[:-1], fixture["tasks"])

    def test_missing_usage_is_not_free(self):
        for calls in [[], [{"prompt": None, "completion": 1}], [{"prompt": 5, "completion": 0}]]:
            with self.assertRaises(ValueError):
                agent_score.cost(calls)
        self.assertEqual(agent_score.cost([{"prompt": 4, "completion": 2}]), 500)
