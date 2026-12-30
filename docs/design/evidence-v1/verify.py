#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Check bounded examples in the proposal. No engine, external files or network."""
import hashlib
import itertools
import json
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent


def check(condition, message):
    if not condition:
        raise ValueError(message)


def scale_v1(count):
    """Fixed-width paths, ordinary UTF-8 bytes and deterministic lexicographic order."""
    for i in range(count):
        name = f"pkg/{i // 100:04}/leaf_{i:06}.rs"
        data = f"pub fn leaf_{i:06}() -> u32 {{ {i} }}\n"
        yield name.encode("ascii"), data.encode("utf-8")


def tree_digest(count):
    """Fixture manifest only. This is not a dctx ID."""
    digest = hashlib.sha256(b"scale_v1\0")
    for path, data in scale_v1(count):
        for part in (path, data):
            digest.update(len(part).to_bytes(8, "little"))
            digest.update(part)
    return digest.hexdigest()


def cover(problem, case):
    """Enumerate all permitted skip/full/reference combinations, including ties."""
    rows = problem["rows"]
    keys = sorted(rows)
    refs = set(case.get("verified_refs", []))
    invalid = set(case.get("invalid", []))
    check(refs | invalid <= set(keys), case["id"])
    options = []
    for key in keys:
        choices = ["skip"]
        if key not in invalid:
            choices.append("full")
            if key in refs:
                choices.append("ref")
        options.append(choices)
    seen_cover = False
    best = None
    checked = 0
    for modes in itertools.product(*options):
        if checked == case.get("evaluations"):
            return ("feasible" if best else "search_limit", best, checked)
        checked += 1
        chosen = {k: m for k, m in zip(keys, modes) if m != "skip"}
        if any(set(rows[k].get("requires", [])) - chosen.keys() for k in chosen):
            continue
        if any(len({rows[k]["group"] for k in chosen if u in rows[k]["covers"]}) < n
               for u, n in problem["demand"].items()):
            continue
        seen_cover = True
        wire = problem["base"] + sum(rows[k][m] for k, m in chosen.items())
        expanded = problem["base"] + sum(rows[k]["full"] for k in chosen)
        if wire > case["wire"] or expanded > case["expanded"]:
            continue
        score = (wire, expanded, len(chosen), tuple(chosen.items()))
        if best is None or score < best:
            best = score
    return ("optimal" if best else "budget" if seen_cover else "unknown", best, checked)


def check_plans(suite):
    total = 0
    count = 0
    for problem in suite:
        keys = set(problem["rows"])
        for row in problem["rows"].values():
            check(set(row.get("requires", [])) <= keys, "unknown dependency")
            check(set(row["covers"]) <= problem["demand"].keys(), "unknown claim")
        for case in problem["cases"]:
            status, best, visited = cover(problem, case)
            result = [status]
            if best:
                result.extend([best[0], best[1], [k + "/" + m for k, m in best[3]]])
            check(result == case["expect"], (case["id"], result, case["expect"]))
            count += 1
            total += visited
    return count, total


def check_delivery(traces):
    """Single payload and one pending offer. All events are in memory."""
    reset_events = {"reset", "restart", "fork", "compact", "change_model", "disconnect"}
    for trace in traces:
        epoch = 0
        pending = None
        authorized = True
        delivered = proof = False
        possible = []
        for event in trace["events"]:
            if event == "offer" and authorized:
                pending = epoch
            elif event in {"ack", "foreign_ack", "late_ack"}:
                recipient = "other" if event == "foreign_ack" else "current"
                received_epoch = epoch - 1 if event == "late_ack" else epoch
                if recipient == "current" and pending == received_epoch == epoch:
                    delivered = True
                    pending = None
            elif event == "proof" and delivered:
                proof = True
            elif event in reset_events or event == "revoke":
                epoch += 1
                pending = None
                delivered = proof = False
                if event == "revoke":
                    authorized = False
            elif event == "expire":
                proof = False
            elif event == "use":
                possible.append("blocked" if not authorized else
                                "ref" if delivered and proof else "full")
            elif event not in {"discount", "proof", "loss"}:
                raise ValueError(event)
        check(possible == trace["expect"], (trace["id"], possible))


def check_bindings(cases):
    """Toy unique-name resolver. Observe both nearer and empty buckets."""
    for case in cases:
        table = {}
        reads = {}
        last = None
        replay = []
        for bucket, values in case["edits"]:
            table[bucket] = tuple(values)
            if last is None or any(table.get(k, ()) != v for k, v in reads.items()):
                reads = {}
                last = "missing"
                for name in case["order"]:
                    reads[name] = table.get(name, ())
                    if reads[name]:
                        last = reads[name][0] if len(reads[name]) == 1 else "ambiguous"
                        break
            # Independently recompute from all visible buckets.
            hits = next((table[k] for k in case["order"] if table.get(k)), ())
            cold = "missing" if not hits else "ambiguous" if len(hits) > 1 else hits[0]
            check(last == cold, (case["id"], "stale binding", bucket))
            replay.append(last)
        check(replay == case["expect"], (case["id"], replay))


def check_charges(cases):
    """A synthetic receipt has either total or disjoint uncached input counts."""
    for case in cases:
        totals = {}
        for receipt in case["receipts"]:
            identity, kind, value, read, write, output = receipt
            check(kind in {"inclusive", "disjoint"}, kind)
            uncached = value - read - write if kind == "inclusive" else value
            check(min(uncached, read, write, output) >= 0, "counter mismatch")
            charge = sum(a * b for a, b in zip([uncached, read, write, output], case["rates"]))
            check(totals.setdefault(identity, (receipt, charge)) == (receipt, charge),
                  "conflicting receipt")
        result = sum(pair[1] for pair in totals.values()) if totals else None
        check(result == case["expect"], (case["id"], result))


def check_ready(v, raw):
    frame = (HERE / "range-ready.json").read_bytes()
    answer = json.loads(frame)
    encoded = json.dumps(answer, separators=(",", ":"), ensure_ascii=False).encode() + b"\n"
    check(frame == encoded and len(frame) == 1145, "wire format")
    check(hashlib.sha256(frame).hexdigest() ==
          "2f0e8d4f10129b253ef61718a3dbbe0853f98839cfb36ebf332f6183f939a972",
          "golden response drift")
    check(answer["id"] == v["request"]["id"] and answer["status"] == "ready", "correlation")
    claim, = answer["claims"]
    witness, = answer["witnesses"]
    occurrence, = witness["occurrences"]
    fragment, = answer["fragments"]
    citation, = fragment["citations"]
    expected = v["request"]["claims"][0]
    check(claim["id"] == expected["id"] and claim["state"] == "satisfied", "coverage")
    check(claim["witness_ids"] == [witness["id"]] and
          claim["fragment_ids"] == [fragment["id"]], "broken claim links")
    check(occurrence["path"] == expected["path"] and
          occurrence["id"] == citation["occurrence"], "broken path")
    for key in ("start", "end"):
        check(expected[key] == occurrence[key] == citation[key], "span mismatch")
    check(witness["inputs"] == [occurrence["object"]] ==
          [f"dctx:object:v1:sha256:{v['object_sha256']}:{len(raw)}"], "wrong object")
    payload = fragment["content"].encode()
    check(payload == b"src/lib.rs:1-1\n" + raw and citation["lines"] == [1, 1], "citation")
    digest = hashlib.sha256(b"dctx-chunk-v1\0")
    for part in (fragment["role"].encode(), occurrence["target"].encode(), payload):
        digest.update(len(part).to_bytes(8, "little"))
        digest.update(part)
    check(fragment["payload_id"] == f"chunk:v1:sha256:{digest.hexdigest()}:{len(payload)}",
          "chunk mismatch")
    check(all(len(frame) <= limit for limit in v["request"]["limits"].values()),
          "frame over budget")


def check_contract(v):
    protocol = (HERE / "PROTOCOL.md").read_text(encoding="utf-8")
    examples = re.findall(r"```json\n(.*?)\n```", protocol, re.S)
    check(len(examples) == 2, "expected two wire fixtures")
    request, refusal = map(json.loads, examples)
    check(request == v["request"], "request drift")
    check(refusal == {"v": 1, "id": request["id"], "status": "blocked",
                      "reason": "unavailable"}, "refusal drift")
    raw = v["file"].encode("utf-8")
    claim, = request["claims"]
    check((claim["start"], claim["end"]) == (0, len(raw)), "invalid range")
    check(hashlib.sha256(raw).hexdigest() == v["object_sha256"], "fixture changed")
    check_ready(v, raw)
    plan = (HERE / "ACCEPTANCE.md").read_text(encoding="utf-8")
    check(re.findall(r"^\| (C\d+) \|", plan, re.M) ==
          [f"C{i:02}" for i in range(1, 20)], "failure matrix drift")
    check(re.findall(r"^\| (S\d) ·", plan, re.M) ==
          [f"S{i}" for i in range(7)], "stage drift")
    for n, digest in v["scale_v1"].items():
        check(tree_digest(int(n)) == digest, ("corpus changed", n))


def main():
    v = json.loads((HERE / "vectors.json").read_text(encoding="utf-8"))
    check_contract(v)
    cases, attempts = check_plans(v["planning"])
    check_delivery(v["delivery"])
    check_bindings(v["binding"])
    check_charges(v["accounting"])
    print(f"PASS proposal only: {cases} planning cases, {attempts} combinations, "
          f"{len(v['delivery'])} receipt traces, {len(v['binding'])} lookup traces, "
          f"{len(v['accounting'])} accounting cases, {len(v['scale_v1'])} corpus digests, "
          "3 wire examples, 7 stage labels, 19 case labels")


if __name__ == "__main__":
    main()
