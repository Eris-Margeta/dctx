#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Exercise the v1 JSON Schema with local fixtures and an explicitly pinned CLI."""

import copy
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from jsonschema import Draft202012Validator

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
FRAME_LIMIT = 1 << 20
CANARY = "evidence-schema-hidden-fixture"
SCHEMA = json.loads((HERE / "evidence-v1.schema.json").read_bytes())
GOLDEN = (HERE.parent / "range-ready.json").read_bytes()
VECTORS = json.loads((HERE.parent / "vectors.json").read_bytes())


def validator(definition):
    return Draft202012Validator({
        "$schema": SCHEMA["$schema"],
        "$defs": SCHEMA["$defs"],
        "$ref": f"#/$defs/{definition}",
    })


def distinct_mapping(pairs):
    mapping = {}
    for key, value in pairs:
        if key in mapping:
            raise ValueError(f"duplicate JSON member: {key}")
        mapping[key] = value
    return mapping


def frame(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8") + b"\n"


def range_claim(identifier, path, start, end):
    return {"id": identifier, "kind": "range", "path": path, "start": start, "end": end}


def request_with(*claims, mode="captured", identifier="q1"):
    request = copy.deepcopy(VECTORS["request"])
    request.update(id=identifier, source={"mode": mode}, claims=list(claims))
    return request


class EvidenceSchema(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        selected = Path(os.environ.get("DCTX_TEST_BIN", ""))
        expected = ROOT / "target" / "release" / "dctx-cli"
        if not selected.is_absolute() or selected.resolve() != expected.resolve():
            raise ValueError(f"DCTX_TEST_BIN must name the absolute path {expected}")
        if not selected.is_file() or not os.access(selected, os.X_OK):
            raise ValueError(f"evidence-enabled release CLI is missing or not executable: {selected}")
        cls.binary = selected.resolve()
        cls.requests = validator("requestFrame")
        cls.replies = validator("replyFrame")
        cls.any_frame = Draft202012Validator(SCHEMA)
        Draft202012Validator.check_schema(SCHEMA)

    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="dctx-evidence-schema-")
        self.addCleanup(temporary.cleanup)
        self.temp = Path(temporary.name)
        self.project = self.temp / "project"
        self.project.mkdir()
        self.env = {}
        for variable, location in {
            "HOME": "home", "USERPROFILE": "home", "TMPDIR": "tmp",
            "XDG_CACHE_HOME": "cache", "XDG_CONFIG_HOME": "config", "XDG_DATA_HOME": "data",
            "XDG_STATE_HOME": "state", "DCTX_CACHE_DIR": "unexpected-cache",
        }.items():
            self.env[variable] = str(self.temp / location)
            if variable != "DCTX_CACHE_DIR":
                (self.temp / location).mkdir(exist_ok=True)
        self.write("src/lib.rs", VECTORS["file"].encode("utf-8"))
        self.write(".env", CANARY.encode())

    def write(self, name, data):
        destination = self.project / name
        destination.parent.mkdir(exist_ok=True, parents=True)
        destination.write_bytes(data)

    def run_cli(self, command, input_bytes, status):
        output = subprocess.run(
            [str(self.binary), "evidence", "--place", ".", *command],
            input=input_bytes, capture_output=True, timeout=15, cwd=self.project, env=self.env,
        )
        self.assertEqual(output.returncode, status, output.stderr.decode(errors="replace"))
        self.assertNotIn(str(self.temp).encode(), output.stdout)
        for stream in (output.stdout, output.stderr):
            self.assertNotIn(CANARY.encode(), stream)
        self.assertFalse((self.temp / "unexpected-cache").exists())
        return output.stdout

    def decode(self, raw):
        self.assertTrue(raw.endswith(b"\n"))
        self.assertEqual(raw.count(b"\n"), 1)
        self.assertLessEqual(len(raw), FRAME_LIMIT)
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=distinct_mapping)
        self.replies.validate(value)
        self.any_frame.validate(value)
        return value

    def packet(self, request, status=0):
        self.requests.validate(request)
        self.any_frame.validate(request)
        wire = self.run_cli(["--request", "-"], frame(request), status)
        return self.decode(wire), wire

    def assert_failure(self, reply, status, reason, identifier):
        self.assertEqual(reply, {"v": 1, "id": identifier, "status": status, "reason": reason})

    def assert_links(self, reply, claims, source):
        object_id = f"dctx:object:v1:sha256:{hashlib.sha256(source).hexdigest()}:{len(source)}"
        witnesses = {row["id"]: row for row in reply["witnesses"]}
        fragments = {row["id"]: row for row in reply["fragments"]}
        self.assertEqual([row["id"] for row in reply["claims"]], sorted(claims))
        self.assertEqual(len(witnesses), len(claims))
        for claim in reply["claims"]:
            witness = witnesses[claim["witness_ids"][0]]
            fragment = fragments[claim["fragment_ids"][0]]
            self.assertEqual(witness["inputs"], [object_id])
            occurrences = {row["id"]: row for row in witness["occurrences"]}
            self.assertEqual(len(occurrences), len(witness["occurrences"]))
            for occurrence in occurrences.values():
                self.assertEqual(occurrence["object"], object_id)
                self.assertLessEqual(occurrence["start"], occurrence["end"])
                self.assertLessEqual(occurrence["end"], len(source))
            (citation,) = [row for row in fragment["citations"] if row["occurrence"] in occurrences]
            leaf = occurrences[citation["occurrence"]]
            start, end = citation["start"], citation["end"]
            self.assertEqual((start, end), (leaf["start"], leaf["end"]))
            first, last = citation["lines"]
            self.assertEqual(first, 1 + source[:start].count(b"\n"))
            self.assertEqual(last, first + source[start:end].removesuffix(b"\n").count(b"\n"))
            self.assertEqual(fragment["content"], f"{leaf['path']}:{first}-{last}\n" + source[start:end].decode())

    def test_existing_range_golden_and_captured_reply(self):
        expected = self.decode(GOLDEN)
        source = VECTORS["file"].encode("utf-8")
        reply, _ = self.packet(VECTORS["request"])
        self.assert_links(reply, ["a"], source)
        self.assertNotIn("parser_revision", reply["witnesses"][0])
        # A local project may assign scoped pin and evidence IDs. Check links above,
        # then compare the same stable fields used by the executable contract test.
        for field in ("pin", "projection"):
            reply[field] = expected[field]
        for field in ("producer", "revision", "id"):
            reply["witnesses"][0][field] = expected["witnesses"][0][field]
        reply["witnesses"][0]["occurrences"][0]["id"] = expected["witnesses"][0]["occurrences"][0]["id"]
        for field in ("witness_ids", "fragment_ids"):
            reply["claims"][0][field] = expected["claims"][0][field]
        reply["fragments"][0]["id"] = expected["fragments"][0]["id"]
        reply["fragments"][0]["citations"][0]["occurrence"] = expected["fragments"][0]["citations"][0]["occurrence"]
        self.assertEqual(reply, expected)

    def test_strict_live_with_utf8_crlf_and_exact_budget(self):
        source = 'one "é\\"\r\ntwo\n'.encode()
        self.write("src/lib.rs", source)
        request = request_with(range_claim("lines", "src/lib.rs", 0, len(source)), mode="strict_live")
        reply, wire = self.packet(request)
        self.assertEqual(reply["guarantee"], "strict_live")
        self.assert_links(reply, ["lines"], source)
        self.assertIn(b"\\r\\n", wire)
        for cap in ("wire_bytes", "expanded_bytes"):
            with self.subTest(cap=cap):
                fitted = copy.deepcopy(request)
                fitted["limits"][cap] = len(wire)
                self.packet(fitted)
                fitted["limits"][cap] -= 1
                blocked, _ = self.packet(fitted, 2)
                self.assert_failure(blocked, "error", "budget", "q1")

    def test_declaration_and_contains_provenance(self):
        source = "pub mod outer {\n    pub fn café() {}\n}\n".encode()
        self.write("src/lib.rs", source)
        declaration = {"id": "declaration", "kind": "declaration", "path": "src/lib.rs", "symbol": "outer::café"}
        relation = {"id": "relation", "kind": "relation", "path": "src/lib.rs", "edge": "contains", "from": "outer", "to": "outer::café"}
        reply, _ = self.packet(request_with(relation, declaration))
        self.assert_links(reply, ["declaration", "relation"], source)
        for witness in reply["witnesses"]:
            self.assertEqual(witness["method"], "syntax")
            self.assertGreater(witness["parser_revision"], 0)
        relation_witness = next(row for row in reply["witnesses"] if row["edges"])
        (edge,), (site,) = relation_witness["edges"], relation_witness["sites"]
        endpoints = {row["id"]: row for row in relation_witness["occurrences"]}
        self.assertEqual(edge["site"], site["id"])
        self.assertEqual(endpoints[edge["from"]]["target"], "s:src/lib.rs#outer")
        child = endpoints[edge["to"]]
        self.assertEqual((child["target"], child["start"], child["end"]), ("s:src/lib.rs#outer::café", site["start"], site["end"]))
        invalid = copy.deepcopy(reply)
        invalid["witnesses"][0].pop("parser_revision")
        self.assertFalse(self.replies.is_valid(invalid))

    def test_hello_packet_close_and_packet_before_hello(self):
        hello = {"v": 1, "id": "h1", "op": "hello"}
        close = {"v": 1, "id": "c1", "op": "close"}
        for value in (hello, close, VECTORS["request"]):
            self.requests.validate(value)
        raw = self.run_cli(["--stdio"], b"".join(map(frame, (VECTORS["request"], hello, VECTORS["request"], close))), 0)
        refused, capabilities, packet, closed = map(self.decode, raw.splitlines(keepends=True))
        self.assert_failure(refused, "error", "invalid", None)
        self.assertEqual(capabilities["id"], "h1")
        self.assertIn("relation:contains", capabilities["claims"])
        self.assertEqual(capabilities["delivery"], ["full"])
        self.assertEqual(packet["status"], "ready")
        self.assertEqual(closed, {"v": 1, "id": "c1", "status": "closed"})

    def test_host_transfer_schema_and_local_capability_boundary(self):
        request = request_with(range_claim("a", "src/lib.rs", 0, 14), range_claim("b", "src/lib.rs", 0, 3))
        full, _ = self.packet(request)
        host_request = dict(request, delivery="allow_refs", receiver="host-reader", epoch=0)
        local, _ = self.packet(host_request)
        self.assertNotIn("offer", local)
        self.assertNotIn("receiver_epoch", local)
        self.assertTrue(all(fragment["mode"] == "full" for fragment in local["fragments"]))
        for removed in ("receiver", "epoch"):
            incomplete = dict(host_request)
            del incomplete[removed]
            self.assertFalse(self.requests.is_valid(incomplete))
        full_offer = dict(full, receiver_epoch=0, offer="1" * 32)
        self.replies.validate(full_offer)
        mixed = copy.deepcopy(full_offer)
        mixed["fragments"][0]["mode"] = "ref"
        del mixed["fragments"][0]["content"]
        self.replies.validate(mixed)
        all_refs = copy.deepcopy(mixed)
        all_refs["fragments"][1]["mode"] = "ref"
        del all_refs["fragments"][1]["content"]
        self.assertFalse(self.replies.is_valid(all_refs))
        del all_refs["offer"]
        self.replies.validate(all_refs)
        del all_refs["receiver_epoch"]
        self.assertFalse(self.replies.is_valid(all_refs))
        del mixed["offer"]
        self.assertFalse(self.replies.is_valid(mixed))

    def test_schema_refuses_bad_shapes_and_hostile_discriminants(self):
        baseline = VECTORS["request"]
        candidates = [
            dict(baseline, v=2), dict(baseline, claims=[]), dict(baseline, receiver="foreign"),
            dict(baseline, delivery="maybe"), dict(baseline, op="pin"), dict(baseline, id="q1\n"),
            dict(baseline, limits={"wire_bytes": FRAME_LIMIT + 1, "expanded_bytes": 1}),
            dict(baseline, source={"mode": "captured", "locator": "bad"}),
        ]
        for name in ("/root.rs", "src/../file.rs", "src//file.rs", "src/x./file.rs", "src\\file.rs", "src/file.rs\n"):
            candidates.append(request_with(range_claim("a", name, 0, 1)))
        for malformed in candidates:
            self.assertFalse(self.requests.is_valid(malformed), malformed)
        golden = json.loads(GOLDEN)
        golden["witnesses"][0]["parser_revision"] = 2
        self.assertFalse(self.replies.is_valid(golden))
        for value in (
            {"v": 1, "id": None, "status": "blocked", "reason": "invalid"},
            {"v": 1, "id": "q1", "status": "error", "reason": "unavailable"},
            {"v": 1, "id": "q1", "status": "error", "reason": "future"},
            {"v": 1, "id": "q1", "status": "error", "reason": "io", "fragments": []},
        ):
            self.assertFalse(self.replies.is_valid(value), value)

    def test_real_refusals_and_transport_negative_controls(self):
        for name in (".env", "missing.rs"):
            blocked, _ = self.packet(request_with(range_claim("a", name, 0, 1)), 1)
            self.assert_failure(blocked, "blocked", "unavailable", "q1")
        backwards, _ = self.packet(request_with(range_claim("a", "src/lib.rs", 2, 1)), 2)
        self.assert_failure(backwards, "error", "invalid", "q1")
        duplicate_id = request_with(range_claim("a", "src/lib.rs", 0, 1), range_claim("a", "src/lib.rs", 0, 2))
        duplicate, _ = self.packet(duplicate_id, 2)
        self.assert_failure(duplicate, "error", "invalid", "q1")
        raw = frame(VECTORS["request"])
        for invalid in (b'{"v":1,"v":' + raw[5:], raw.rstrip(b"\n") + b" []\n", raw.replace(b'"v":1', b'"v":1.0')):
            answer = self.decode(self.run_cli(["--request", "-"], invalid, 2))
            self.assert_failure(answer, "error", "invalid", None)
        exact_tokens = copy.deepcopy(VECTORS["request"])
        exact_tokens["limits"]["exact_tokens"] = 100
        unsupported, _ = self.packet(exact_tokens, 2)
        self.assert_failure(unsupported, "error", "unsupported", "q1")
        explicit_nulls = copy.deepcopy(VECTORS["request"])
        explicit_nulls.update(receiver=None, epoch=None)
        explicit_nulls["limits"]["evaluations"] = None
        explicit_nulls["source"]["pin"] = None
        self.packet(explicit_nulls)
        too_tiny = copy.deepcopy(VECTORS["request"])
        too_tiny["limits"]["wire_bytes"] = 1
        self.requests.validate(too_tiny)
        self.assertEqual(self.run_cli(["--request", "-"], frame(too_tiny), 2), b"")


if __name__ == "__main__":
    unittest.main(verbosity=2)
