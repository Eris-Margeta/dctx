#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Exercise the local evidence CLI on the pinned synthetic scale_v1 recipe.

Default: 16 files, one block, three samples per state. Use --smoke for one
sample and one edit, or --scale-files for a larger fixture. --blocks 3 --warmups 5 --samples 100 sets the B3 sampling
counts for these arms. This is a partial B3 harness, not a promotion gate.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import platform
from queue import Empty, Queue
import re
import subprocess
import tempfile
from threading import Thread
import time

ROOT = Path(__file__).resolve().parents[2]
DESIGN = ROOT / "docs/design/evidence-v1"
SCALES = (16, 1_000, 100_000)
FRAME_CAP = 8192
TIMEOUT = 15
ARMS = ("direct_range", "fresh_range", "fresh_declaration", "warm_declaration")
COUNTERS = ("reads", "source_bytes", "parsed", "fact_hits", "wire_bytes", "expanded_bytes")


def recipe():
    spec = importlib.util.spec_from_file_location("evidence_scale_v1", DESIGN / "verify.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def generate(place: Path, count: int) -> dict:
    """Check length-framed bytes while materializing a fresh fixture."""
    frozen = json.loads((DESIGN / "vectors.json").read_text(encoding="utf-8"))["scale_v1"]
    tree = hashlib.sha256(b"scale_v1\0")
    previous = None
    target = unrelated = None
    place.mkdir()
    for i, (path, body) in enumerate(recipe().scale_v1(count)):
        for part in (path, body):
            tree.update(len(part).to_bytes(8, "little"))
            tree.update(part)
        relative = path.decode("ascii")
        leaf = place / relative
        if leaf.parent != previous:
            leaf.parent.mkdir(parents=True, exist_ok=True)
            previous = leaf.parent
        leaf.write_bytes(body)
        if i == count // 2:
            target = relative
        if i == 0:
            unrelated = relative
    if tree.hexdigest() != frozen[str(count)] or target is None or unrelated is None:
        raise ValueError("fixture differs from the frozen scale_v1 manifest")
    return {"files": count, "sha256": tree.hexdigest(), "target": target, "unrelated": unrelated}


def environment(home: Path) -> dict[str, str]:
    home.mkdir()
    env = {"DCTX_AUTO_CLEAN": "0", "NO_COLOR": "1", "TZ": "UTC", "LC_ALL": "C"}
    for names, directory in (
        (("HOME", "USERPROFILE"), "home"),
        (("XDG_CONFIG_HOME", "APPDATA"), "config"),
        (("XDG_DATA_HOME", "LOCALAPPDATA"), "data"),
        (("XDG_CACHE_HOME",), "cache-home"),
        (("TMP", "TEMP", "TMPDIR"), "tmp"),
    ):
        folder = home / directory
        folder.mkdir()
        env.update(dict.fromkeys(names, str(folder)))
    env["DCTX_CACHE_DIR"] = str(home / "cache")
    if os.name == "nt" and "SystemRoot" in os.environ:
        env["SystemRoot"] = os.environ["SystemRoot"]
    return env


def packet(path: str) -> dict:
    return {"v": 1, "id": "q1", "op": "packet", "source": {"mode": "captured"},
            "claims": [{"id": "a", "kind": "declaration", "path": path, "symbol": Path(path).stem}],
            "limits": {"wire_bytes": FRAME_CAP, "expanded_bytes": FRAME_CAP}, "delivery": "full"}


def encode(frame: dict) -> bytes:
    return json.dumps(frame, separators=(",", ":")).encode("ascii") + b"\n"


def require_frame(raw: bytes, correlation: str) -> dict:
    if len(raw) > FRAME_CAP or not raw.endswith(b"\n") or raw.count(b"\n") != 1:
        raise ValueError("invalid or oversized evidence frame")
    frame = json.loads(raw)
    if not isinstance(frame, dict) or frame.get("v") != 1 or frame.get("id") != correlation:
        raise ValueError("wrong evidence frame version or correlation")
    if frame.get("status") != "ready":
        raise ValueError(f"evidence refused: {frame.get('reason')}")
    return frame


def validate_packet(raw: bytes, path: str, expected: bytes, kind: str) -> dict:
    frame = require_frame(raw, "q1")
    body = expected if kind == "range" else expected.rstrip(b"\n")
    method = "read" if kind == "range" else "syntax"
    try:
        witness, = frame["witnesses"]
        fragment, = frame["fragments"]
        claim, = frame["claims"]
        occurrence, = witness["occurrences"]
        citation, = fragment["citations"]
        holds = (
            frame["guarantee"] == "captured"
            and frame["coverage"] == "complete"
            and bool(frame["pin"])
            and claim["state"] == "satisfied"
            and claim["witness_ids"] == [witness["id"]]
            and claim["fragment_ids"] == [fragment["id"]]
            and witness["method"] == method
            and occurrence["path"] == path
            and occurrence["start"] == citation["start"] == 0
            and occurrence["end"] == citation["end"] == len(body)
            and citation["occurrence"] == occurrence["id"]
            and citation["lines"] == [1, 1]
            and fragment["mode"] == "full"
            and fragment["content"].encode("utf-8") == path.encode("ascii") + b":1-1\n" + body
        )
    except (AttributeError, KeyError, TypeError, ValueError):
        holds = False
    if not holds:
        raise ValueError(f"evidence did not prove the fixture's exact {kind}")
    return frame


def counters(stderr: bytes) -> dict[str, int]:
    rows = [line for line in stderr.splitlines() if line.startswith(b"reads=")]
    if len(rows) != 1 or not re.fullmatch(rb"[a-z_]+=[0-9]+( [a-z_]+=[0-9]+)*", rows[0]):
        raise ValueError("missing or malformed evidence --explain counters")
    pairs = [part.split("=") for part in rows[0].decode("ascii").split()]
    result = {key: int(value) for key, value in pairs}
    if len(result) != len(pairs) or not set(COUNTERS).issubset(result):
        raise ValueError("repeated or missing evidence --explain counters")
    return result


class Stream:
    """One local NDJSON subprocess with a bounded wait per exchange."""

    def __init__(self, command: list[str], place: Path, env: dict[str, str]):
        self.command, self.place, self.env = command, place, env

    def __enter__(self):
        started = time.perf_counter_ns()
        self.process = subprocess.Popen(self.command, cwd=self.place, env=self.env,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL)
        self.replies = Queue(maxsize=1)
        self.reader = Thread(target=self._read, daemon=True)
        self.reader.start()
        try:
            hello = require_frame(self.exchange({"v": 1, "id": "hello", "op": "hello"}), "hello")
            if "packet" not in hello.get("operations", []):
                raise ValueError("evidence stdio did not advertise packet")
        except Exception:
            self._stop()
            raise
        self.startup_ns = time.perf_counter_ns() - started
        return self

    def _read(self):
        while line := self.process.stdout.readline(FRAME_CAP + 1):
            self.replies.put(line, timeout=TIMEOUT)
        self.replies.put(b"", timeout=TIMEOUT)

    def exchange(self, request: dict) -> bytes:
        self.process.stdin.write(encode(request))
        self.process.stdin.flush()
        try:
            return self.replies.get(timeout=TIMEOUT)
        except Empty as error:
            raise TimeoutError("evidence stdio response timed out") from error

    def _stop(self):
        if self.process.poll() is None:
            self.process.kill()
        self.process.wait(timeout=TIMEOUT)
        self.reader.join(timeout=1)
        self.process.stdin.close()
        self.process.stdout.close()

    def __exit__(self, error_type, *_):
        try:
            if error_type is None:
                self.process.stdin.close()
                if self.process.wait(timeout=TIMEOUT) != 0:
                    raise ValueError("evidence stdio failed to close at EOF")
        finally:
            self._stop()


def request_arm(arm: str, command: list[str], place: Path, env: dict[str, str],
                path: str, expected: bytes, stream: Stream | None) -> dict:
    start = time.perf_counter_ns()
    actual_counters = None
    pin = None
    wire_bytes = None
    code = None
    try:
        if arm == "direct_range":
            with (place / path).open("rb") as source:
                result = source.read(len(expected))
            elapsed = time.perf_counter_ns() - start
            if result != expected:
                raise ValueError("direct source bytes disagree with the fixture oracle")
            actual_counters = {"reads": 1, "source_bytes": len(result)}
        else:
            if arm == "warm_declaration":
                raw = stream.exchange(packet(path))
                elapsed = time.perf_counter_ns() - start
            else:
                flags = ["--range", path, "0", str(len(expected)), "--max-bytes", str(FRAME_CAP)]
                if arm == "fresh_declaration":
                    flags = ["--request", "-"]
                result = subprocess.run(command + flags + ["--explain"], cwd=place, env=env,
                                        input=encode(packet(path)) if arm == "fresh_declaration" else b"",
                                        capture_output=True, timeout=TIMEOUT)
                elapsed = time.perf_counter_ns() - start
                code = result.returncode
                if code != 0:
                    try:
                        require_frame(result.stdout, "q1")
                    except ValueError as error:
                        raise ValueError(f"evidence exited {code}: {error}") from error
                    raise ValueError(f"evidence exited {code} after reporting ready")
                raw, actual_counters = result.stdout, counters(result.stderr)
                if (actual_counters["wire_bytes"] != len(raw)
                        or actual_counters["expanded_bytes"] != len(raw)):
                    raise ValueError("engine counters disagree with the full frame length")
                if actual_counters["reads"] != 1 or actual_counters["source_bytes"] != len(expected):
                    raise ValueError("source read counters disagree with the one-leaf fixture")
                if actual_counters["parsed"] != int(arm == "fresh_declaration"):
                    raise ValueError("fresh parse count disagrees with the requested proof method")
            frame = validate_packet(raw, path, expected, "range" if arm == "fresh_range" else "declaration")
            wire_bytes = len(raw)
            pin = frame["pin"]
            frame_sha256 = hashlib.sha256(raw).hexdigest()
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        return {"elapsed_ns": time.perf_counter_ns() - start, "status": "failed",
                "exit_code": code, "error": str(error).replace(str(place), "<fixture>")}
    return {"elapsed_ns": elapsed, "status": "ok", "exit_code": code,
            "counters": actual_counters, "wire_bytes": wire_bytes, "pin": pin,
            "frame_sha256": None if arm == "direct_range" else frame_sha256}


def states(original: bytes, edits: int):
    changed = re.sub(rb"\{ [0-9]+ \}", b"{ 0 }", original)
    yield "unchanged", original
    yield "unrelated_edit", original
    for ordinal in range(edits):
        yield f"target_edit_{ordinal + 1}", changed if ordinal % 2 == 0 else original
    yield "restored", original


def measure_case(binary: Path, case: Path, count: int, samples: int, warmups: int, edits: int) -> dict:
    case.mkdir()
    places = {arm: case / arm / "project" for arm in ARMS}
    envs = {}
    fixtures = []
    for arm, place in places.items():
        place.parent.mkdir()
        fixtures.append(generate(place, count))
        envs[arm] = environment(place.parent / "environment")
    fixture = fixtures[0]
    path = fixture["target"]
    original = (places["direct_range"] / path).read_bytes()
    command = [str(binary), "evidence", "--place", "."]
    rows = []
    startup_ns = None
    try:
        with Stream(command + ["--stdio"], places["warm_declaration"], envs["warm_declaration"]) as stream:
            startup_ns = stream.startup_ns
            for _ in range(warmups):
                validate_packet(stream.exchange(packet(path)), path, original, "declaration")

            unchanged_pin = None
            previous = original
            for name, expected in states(original, edits):
                if name == "unrelated_edit":
                    for place in places.values():
                        (place / fixture["unrelated"]).write_bytes(b"pub fn unrelated_edit() {}\n")
                if expected != previous:
                    for place in places.values():
                        (place / path).write_bytes(expected)
                previous = expected
                for index in range(samples):
                    pair = {}
                    for arm in ARMS if index % 2 == 0 else reversed(ARMS):
                        entry = request_arm(arm, command, places[arm], envs[arm], path,
                                            expected, stream if arm == "warm_declaration" else None)
                        rows.append({"state": name, "sample": index, "arm": arm, **entry})
                        if entry["status"] != "ok":
                            return {"fixture": fixture, "startup_ns": startup_ns, "rows": rows,
                                    "failure": f"{arm} failed in {name}"}
                        pair[arm] = entry
                    fresh = pair["fresh_declaration"]
                    warm = pair["warm_declaration"]
                    unchanged_pin = unchanged_pin or warm["pin"]
                    if fresh["frame_sha256"] != warm["frame_sha256"]:
                        raise ValueError(f"fresh and warm declaration frames disagree in {name}")
                    if (warm["pin"] == unchanged_pin) != (expected == original):
                        raise ValueError(f"declaration pin failed the fixture edit oracle in {name}")
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        return {"fixture": fixture, "startup_ns": startup_ns, "rows": rows,
                "failure": str(error).replace(str(case), "<case>")}
    created_cache = any(Path(env["DCTX_CACHE_DIR"]).exists() for env in envs.values())
    return {"fixture": fixture, "startup_ns": startup_ns, "rows": rows,
            "failure": "default evidence unexpectedly created a cache" if created_cache else None}


def summarize(rows: list[dict]) -> dict:
    groups = {}
    for row in rows:
        if row["status"] == "ok":
            groups.setdefault(row["state"], {}).setdefault(row["arm"], []).append(row["elapsed_ns"])
    for arms in groups.values():
        for arm, elapsed in arms.items():
            ordered = sorted(elapsed)
            arms[arm] = {"samples": len(ordered), **{
                f"p{p}_ns": ordered[math.ceil(len(ordered) * p / 100) - 1] for p in (50, 95, 99)}}
    return groups


def bounded(value: str, lo: int, hi: int) -> int:
    number = int(value)
    if not lo <= number <= hi:
        raise argparse.ArgumentTypeError(f"expected a value from {lo} to {hi}")
    return number


def check_revision(version: str, expected: str | None) -> None:
    """Reject stale builds before creating corpora. The CLI embeds a short commit."""
    if expected is None:
        return
    revision = re.search(r" \(([a-fA-F0-9]{7,64})\)$", version)
    if (not re.fullmatch(r"[a-fA-F0-9]{7,64}", expected)
            or revision is None or not expected.lower().startswith(revision[1].lower())):
        raise ValueError("binary commit does not match --source-revision")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/dctx-cli")
    parser.add_argument("--output", type=Path, help="write JSON here instead of stdout")
    parser.add_argument("--smoke", action="store_true", help="force one 16-file block, sample and edit")
    parser.add_argument("--scale-files", type=int, choices=SCALES, action="append",
                        help="repeat to select multiple fixture sizes; default 16")
    parser.add_argument("--samples", type=lambda n: bounded(n, 1, 100), default=3)
    parser.add_argument("--blocks", type=lambda n: bounded(n, 1, 3), default=1)
    parser.add_argument("--warmups", type=lambda n: bounded(n, 1, 5), default=1)
    parser.add_argument("--edits", type=lambda n: bounded(n, 1, 10), default=2)
    parser.add_argument("--source-revision", help="candidate binary build revision, if recorded")
    parser.add_argument("--base-revision", help="reference revision, if recorded")
    parser.add_argument("--compiler", help="candidate binary compiler, if recorded")
    parser.add_argument("--features", help="candidate binary feature set, if recorded")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if args.output and args.output.resolve() == binary:
        parser.error("--output must not replace the benchmark binary")
    if args.smoke:
        args.scale_files, args.blocks, args.samples, args.warmups, args.edits = [16], 1, 1, 1, 1
    scales = list(dict.fromkeys(args.scale_files or SCALES[:1]))
    report = {
        "schema": 1, "profile": "local evidence subset of B3",
        "binary": {"sha256": digest(binary), "source_revision": args.source_revision,
                   "base_revision": args.base_revision, "compiler": args.compiler,
                   "features": args.features},
        "workspace_lockfile_sha256": digest(ROOT / "Cargo.lock"),
        "recipe_sha256": digest(DESIGN / "verify.py"),
        "platform": {"os": platform.system(), "release": platform.release(),
                     "architecture": platform.machine(), "logical_cpus": os.cpu_count()},
        "settings": {"scale_files": scales, "blocks": args.blocks, "samples": args.samples,
                     "warmups": args.warmups, "edits": args.edits, "wire_cap_bytes": FRAME_CAP,
                     "timeout_seconds": TIMEOUT, "storage": "default ephemeral"},
        "commands": {"direct_range": "Python open/read exact bytes (no evidence proof)",
                     "fresh_range": "dctx evidence --place . --range FILE 0 END --max-bytes 8192 --explain",
                     "fresh_declaration": "dctx evidence --place . --request - --explain",
                     "warm_declaration": "dctx evidence --place . --stdio (hello, then declaration packets)"},
        "unmeasured": ["managed retention, cross-process hits, references, resets and legacy comparison arms",
                       "touch/rename/delete/shadow/fan-out and generated edit sequences",
                       "sealed/disconnected and authoritative-delta workflows, GC and storage thresholds",
                       "warm-stream counters, CPU, peak RSS, page visits and power/background load",
                       "base binary comparison, filesystem and available memory",
                       "network tracing or OS isolation, OS page-cache coldness, provider usage and quality"],
        "cases": [],
    }
    failed = False
    with tempfile.TemporaryDirectory(prefix="dctx-evidence-bench-") as directory:
        root = Path(directory).resolve()
        result = subprocess.run([str(binary), "--version"], cwd=root, env=environment(root / "version"),
                                capture_output=True, check=True, timeout=TIMEOUT)
        report["binary"]["version"] = result.stdout.decode("utf-8").strip()
        try:
            check_revision(report["binary"]["version"], args.source_revision)
        except ValueError as exc:
            parser.error(str(exc))
        for scale in scales:
            for index in range(args.blocks):
                with tempfile.TemporaryDirectory(prefix=f"block-{index}-", dir=root) as scratch:
                    case = measure_case(binary, Path(scratch) / "case", scale, args.samples,
                                        args.warmups, args.edits)
                case.update(block=index, summary=summarize(case["rows"]))
                report["cases"].append(case)
                if case["failure"]:
                    failed = True
                    break
            if failed:
                break
    if digest(binary) != report["binary"]["sha256"]:
        parser.error("binary changed during measurement")
    text = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.output:
        args.output.write_text(text, encoding="utf-8")
    else:
        print(text, end="")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
