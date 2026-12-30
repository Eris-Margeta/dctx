# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Check evidence benchmark inputs, oracles and accounting without launching dctx."""
import importlib.util
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "evidence_performance", Path(__file__).resolve().parents[1] / "evidence_performance.py"
)
bench = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(bench)


class Fixtures(unittest.TestCase):
    def test_scale_matches_pinned_recipe_and_exact_target(self):
        with tempfile.TemporaryDirectory() as directory:
            place = Path(directory) / "project"
            fixture = bench.generate(place, 16)
            self.assertEqual(fixture["sha256"], bench.recipe().tree_digest(16))
            self.assertEqual(fixture["target"], "pkg/0000/leaf_000008.rs")
            self.assertEqual(len(list(place.rglob("*.rs"))), 16)
            original = (place / fixture["target"]).read_bytes()
            self.assertEqual(original, b"pub fn leaf_000008() -> u32 { 8 }\n")
            self.assertEqual(list(bench.states(original, 2)), [
                ("unchanged", original),
                ("unrelated_edit", original),
                ("target_edit_1", b"pub fn leaf_000008() -> u32 { 0 }\n"),
                ("target_edit_2", original),
                ("restored", original),
            ])

    def test_fixture_refuses_recipe_drift(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(bench, "recipe") as recipe:
            recipe.return_value.scale_v1.return_value = iter([(b"file.rs", b"drift")])
            with self.assertRaisesRegex(ValueError, "frozen scale_v1"):
                bench.generate(Path(directory) / "project", 16)

    def test_environment_ignores_ambient_cache_and_index_settings(self):
        with tempfile.TemporaryDirectory() as directory, patch.dict(os.environ, {
            "DCTX_CACHE_DIR": "outside", "DCTX_INDEX_IGNORED": "1", "TOKEN_EXAMPLE": "absent"
        }):
            root = Path(directory) / "environment"
            env = bench.environment(root)
            self.assertNotIn("DCTX_INDEX_IGNORED", env)
            self.assertNotIn("TOKEN_EXAMPLE", env)
            self.assertEqual(env["DCTX_CACHE_DIR"], str(root / "cache"))
            self.assertFalse((root / "cache").exists())


class Verification(unittest.TestCase):
    def test_revision_requires_a_matching_executable_when_specified(self):
        bench.check_revision("dctx 1.3.2 (unknown)", None)
        expected = "0123abc" + "0" * 33
        bench.check_revision("dctx 1.3.2 (0123abc)", expected)
        for version in ("dctx 1.3.2 (unknown)", "dctx 1.3.2 (0123abd)", "dctx 1.3.2"):
            with self.subTest(version=version), self.assertRaisesRegex(ValueError, "binary commit"):
                bench.check_revision(version, expected)

    def test_fixture_response_rejects_wrong_ranges_after_ready(self):
        raw = (bench.DESIGN / "range-ready.json").read_bytes()
        path = "src/lib.rs"
        source = b"pub fn a() {}\n"
        bench.validate_packet(raw, path, source, "range")
        frame = json.loads(raw)
        for key in ("start", "end"):
            malformed = json.loads(raw)
            malformed["fragments"][0]["citations"][0][key] += 1
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "exact range"):
                bench.validate_packet(bench.encode(malformed), path, source, "range")
        with self.assertRaisesRegex(ValueError, "exact range"):
            bench.validate_packet(bench.encode(frame), path, b"pub fn z() {}\n", "range")

    def test_counters_and_missing_measurements_are_distinct(self):
        line = b"reads=1 source_bytes=14 parsed=0 fact_hits=0 wire_bytes=100 expanded_bytes=100\n"
        self.assertEqual(bench.counters(line)["reads"], 1)
        for bad in (b"", line + line, line.replace(b"reads=1", b"reads=1 reads=2"),
                    line.replace(b"reads=1", b"reads=-1")):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                bench.counters(bad)

    def test_nearest_rank_summary_leaves_failures_in_raw_rows(self):
        rows = [{"state": "unchanged", "arm": "test", "status": "ok", "elapsed_ns": n}
                for n in range(1, 101)]
        rows.append({"state": "unchanged", "arm": "test", "status": "failed", "elapsed_ns": 200})
        self.assertEqual(bench.summarize(rows), {"unchanged": {"test": {
            "samples": 100, "p50_ns": 50, "p95_ns": 95, "p99_ns": 99,
        }}})
        self.assertEqual(rows[-1]["status"], "failed")


if __name__ == "__main__":
    unittest.main()
