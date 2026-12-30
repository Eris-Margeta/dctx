# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Check published counters and negative controls. Never start a model."""
import json
from pathlib import Path
import sys
import unittest

BENCH = Path(__file__).resolve().parents[1]
SAMPLES = BENCH.parents[1] / "docs/research/finder-v1"
sys.path.insert(0, str(BENCH))
import agent_cases
import sol_integration as sol
from find_compare import sha


class Accounting(unittest.TestCase):
    def test_usage_must_be_complete_and_not_double_counted(self):
        usage = dict(input_tokens=12, cached_input_tokens=10, output_tokens=5, reasoning_output_tokens=3)
        self.assertEqual(sol.charge(usage), 550)
        self.assertEqual(sol.charge(usage, False), 740)
        for k in sol.USAGE:
            with self.assertRaises(ValueError):
                sol.charge({key: value for key, value in usage.items() if key != k})
        for overrides in (dict(input_tokens=-1), dict(cached_input_tokens=13),
                          dict(reasoning_output_tokens=6), dict(cache_write_input_tokens=1)):
            with self.assertRaises(ValueError):
                sol.charge({**usage, **overrides})

    def test_reject_ungrounded_or_malformed_answers_but_charge_them(self):
        reply = dict(type="agent_message", text='[["x",1]]')
        obs = dict(type="command_execution", command="./observe", exit_code=0, aggregated_output="a")
        usage = dict(input_tokens=12, cached_input_tokens=10, output_tokens=5, reasoning_output_tokens=3)
        def run(*items):
            events = [dict(type="item.completed", item=i) for i in items]
            return sol.score(events + [dict(type="turn.completed", usage=usage)], [("x", 1)], "a")
        self.assertEqual(run(obs, reply)["grades"], [[True, True]])
        for row in (run(reply), run(obs, obs, reply), run(dict(obs, aggregated_output="other"), reply),
                    run(dict(obs, exit_code=1), reply), run(obs, dict(reply, text='[["x",true]]')),
                    run(obs, dict(reply, text="nope")), run(obs, dict(reply, text='[["z",1]]'))):
            self.assertFalse(row["grades"][0][1])
            self.assertEqual(row["usage"], usage)

    def test_published_sessions_and_dollar_equivalents(self):
        d = json.loads((SAMPLES / "sol.json").read_text())
        self.check_sessions(d)

    def check_sessions(self, d):
        self.assertEqual((d["plan"], d["cases"]), (sha(sol.PLAN), sha(agent_cases.PLAN)))
        self.assertEqual(d["trees"], json.loads(agent_cases.BASE.read_text())["trees"])
        self.assertEqual((d["model"], d["effort"]), (sol.MODEL, "low"))
        self.assertEqual(d["facts_verified"], 30)
        rows = d["rows"]
        self.assertEqual([(r["round"], r["project"], r["arm"]) for r in rows],
                         list(sol.schedule(["dctx", "memchr-2.8.3", "serde_json-1.0.149"])))
        self.assertEqual(sol.summary(rows), d["summary"])
        for r in rows:
            self.assertTrue(r["tool_ok"])
            self.assertEqual(r["grades"], [[True, True]] * 10)
            self.assertGreater(r["ms"], 0)
            self.assertGreater(r["bytes"], 0)
            self.assertEqual(set(r["usage"]), set(sol.USAGE))

    def test_published_physical_peer_cut(self):
        d = json.loads((SAMPLES / "partition.json").read_text())
        self.check_partition(d)

    def check_partition(self, d):
        self.assertEqual(d["status"], "pass")
        self.assertEqual({d["local"]["os"], d["peer"]["os"]}, {"Darwin", "Linux"})
        self.assertGreaterEqual(d["measured_cut_ms"], d["requested_cut_ms"])
        self.assertEqual(d["requested_cut_ms"], 30000)
        self.assertEqual((d["blocked_request_frames"], d["blocked_reply_frames"]), (1, 1))
        self.assertEqual(len(set(d["checks"])), 10)
        self.assertIn("policy_refusal_after_restart", d["checks"])
        self.assertIn("same_pin_retry", d["checks"])

    def test_candidate_sessions_and_recovery_use_the_verified_binaries(self):
        trial = json.loads((SAMPLES / "rehearsal.json").read_text())
        self.check_sessions(trial["sol"])
        self.check_partition(trial["partition"])
        identities = trial["binaries"]["sha256"]
        mac, linux = identities["aarch64-apple-darwin"], identities["x86_64-unknown-linux-musl"]
        self.assertEqual(len(set(identities.values())), 4)
        self.assertEqual(trial["sol"]["tools"]["dctx"]["sha256"], mac)
        self.assertEqual(trial["partition"]["local"]["binary_sha256"], mac)
        self.assertEqual(trial["partition"]["peer"]["binary_sha256"], linux)
        self.assertCountEqual([row["sha256"] for row in trial["parity"]], identities.values())
        for row in trial["parity"]:
            self.assertEqual(row["cases"], 30)
            self.assertEqual(row["tool"], trial["sol"]["tools"]["dctx"]["version"])
            self.assertEqual(set(row["response_hashes"]), {"full", "signature", "facts"})
            self.assertEqual(row["response_hashes"], trial["parity"][0]["response_hashes"])


if __name__ == "__main__":
    unittest.main()
