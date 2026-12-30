# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Independent oracles and timing allocation for the real-project comparison."""
import itertools
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import real_projects as bench

SOURCE = b"//! description\npub fn f() {\n    if true {\n    }\n}\n"


class RealSources(unittest.TestCase):
    def test_refuse_ambiguous_names_and_incomplete_body(self):
        target = bench.expected(SOURCE, "f")
        self.assertEqual(target, SOURCE.split(b"\n", 1)[1].rstrip())
        with self.assertRaises(ValueError):
            bench.expected(SOURCE * 2, "f")
        with self.assertRaises(ValueError):
            bench.verify("old_map", b"s:lib.rs#f\npub fn f()", SOURCE, target, "lib.rs", "f")
        with self.assertRaises(ValueError):
            bench.verify("excerpt", b"lib.rs:2-2\n" + target, SOURCE, target, "lib.rs", "f")

    def test_verify_full_proof_projection_and_strict_mode(self):
        gold = bench.expected(SOURCE, "f")
        content = "lib.rs:2-5\n" + gold.decode()
        proof = dict(status="ready", guarantee="strict_live", fragments=[
            dict(content=content, citations=[dict(start=SOURCE.index(gold), end=len(SOURCE)-1, lines=[2, 5])])])
        def check():
            return bench.verify("strict_stream", json.dumps(proof).encode(), SOURCE, gold, "lib.rs", "f")
        self.assertEqual(check(), content.encode())
        proof["guarantee"] = "captured"
        with self.assertRaises(ValueError):
            check()

    def test_timing_uses_all_blocks_and_counts_tokens_once(self):
        rows = [dict(arm="a", task=0, block=i, cold_ns=c * 1000000, warm_ns=[1000, 1000000],
                     output_tokens=100, excerpt_tokens=12, recovery_ns=[0, 0, 0])
                for i, c in enumerate([1, 200, 3])]
        total = bench.summary(rows)["a"]
        self.assertEqual(total["cold_ms"], 3.0)
        self.assertEqual(total["tokens"], 100)
        self.assertEqual(total["tasks"], 1)

    def test_tree_digest_includes_unqueried_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "lib.rs").write_bytes(SOURCE)
            first = bench.tree_digest(root)
            (root / "another").write_text("extra")
            self.assertNotEqual(first, bench.tree_digest(root))


class RecordedResults(unittest.TestCase):
    def test_scale_sample_layout_and_pins(self):
        root = Path(__file__).resolve().parents[3] / "docs/research/real-v1"
        report = json.loads((root / "scale.json").read_text())
        mac = json.loads((root / "macos.json").read_text())
        self.assertEqual(report["binary"]["sha256"], mac["binaries"]["new"]["sha256"])
        self.assertCountEqual(((c["fixture"]["files"], c["block"]) for c in report["cases"]),
                              itertools.product((1000, 100000), range(3)))
        for case in report["cases"]:
            self.assertIsNone(case["failure"])
            groups = {(r["state"], r["arm"]): r for r in case["observations"]}
            self.assertEqual(len(groups), 20)
            for record in case["observations"]:
                self.assertEqual(record["status"], "ok")
                self.assertEqual(len(record["elapsed_ns"]), 100)
                self.assertGreater(min(record["elapsed_ns"]), 0)
            for state in ("unchanged", "unrelated_edit", "target_edit_1", "target_edit_2", "restored"):
                fresh = groups[state, "fresh_declaration"]
                warm = groups[state, "warm_declaration"]
                self.assertEqual(fresh["frame_sha256"], warm["frame_sha256"])
                self.assertEqual(fresh["counters"]["reads"], 1)
                self.assertEqual(warm["pin"] == groups["unchanged", "warm_declaration"]["pin"],
                                 state != "target_edit_1")

    def test_rebuild_aggregates_and_check_public_inputs(self):
        root = Path(__file__).resolve().parents[3] / "docs/research/real-v1"
        reports = {key: json.loads((root / (key + ".json")).read_text())
                   for key in ("macos", "linux", "discovery")}
        mac = reports["macos"]
        for key, report in reports.items():
            with self.subTest(key=key):
                discovery = key == "discovery"
                blocks, repeats = (3, 3) if discovery else (5, 5)
                arms = ("rg", "old", "new") if discovery else (*bench.ARMS, "excerpt")
                tasks = range(len(bench.TASKS))
                rows = report["rows"]
                self.assertEqual(report["trees"], mac["trees"])
                self.assertEqual({name: row["sha256"] for name, row in report["trees"].items()}, bench.TREES)
                self.assertEqual(report["tasks"], list(map(list, bench.TASKS)))
                self.assertEqual(report["tokenizer"], "o200k_base")
                self.assertEqual(report["summary"], bench.summary(rows))
                self.assertCountEqual(((r["block"], r["task"], r["arm"]) for r in rows),
                                      itertools.product(range(blocks), tasks, arms))
                stable = {}
                for r in rows:
                    self.assertEqual(r["project"], bench.TASKS[r["task"]][0])
                    self.assertEqual(len(r["warm_ns"]), repeats)
                    self.assertGreater(min(r["cold_ns"], *r["warm_ns"]), 0)
                    self.assertEqual(len(r["recovery_ns"]), repeats + 1)
                    values = (r["output_tokens"], r["excerpt_tokens"], any(r["recovery_ns"]))
                    self.assertEqual(stable.setdefault((r["arm"], r["task"]), values), values)
                if discovery:
                    for arm in ("old", "new"):
                        self.assertEqual(report["tools"][arm]["sha256"], mac["binaries"][arm]["sha256"])
                    continue
                self.assertEqual(report["inputs"], mac["inputs"])
                self.assertEqual(report["dedupe"], mac["dedupe"])
                for arm in ("old", "new"):
                    self.assertEqual(report["binaries"][arm]["revision"], mac["binaries"][arm]["revision"])
                    self.assertEqual([r["task"] for r in report["dedupe"][arm]], list(tasks))
                    for r in report["dedupe"][arm]:
                        self.assertEqual(r["first"], r["reset"])
                for arm in arms:
                    self.assertEqual(report["summary"][arm]["tokens"], mac["summary"][arm]["tokens"])
                self.assertEqual(report["summary"]["excerpt"]["tokens"],
                                 report["summary"]["strict_stream"]["excerpt_tokens"])
