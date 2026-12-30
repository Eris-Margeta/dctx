#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Time identical file-local source questions. Never call a model or log source text."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import re
import select
import statistics
import subprocess
import tempfile
import time
from functools import lru_cache

from evidence_performance import check_revision, digest, environment, packet

TASKS = (
    ("memchr-2.8.3", "src/memchr.rs", "memchr"),
    ("memchr-2.8.3", "src/memchr.rs", "memchr3"),
    ("memchr-2.8.3", "src/memmem/mod.rs", "find"),
    ("serde_json-1.0.149", "src/ser.rs", "to_vec"),
    ("serde_json-1.0.149", "src/de.rs", "from_slice"),
    ("serde_json-1.0.149", "src/value/mod.rs", "to_value"),
    ("regex-1.13.1", "src/lib.rs", "escape"),
    ("dctx", "src/domain/identity.rs", "object_key"),
    ("dctx", "src/context/chunks.rs", "chunk_id"),
    ("dctx", "src/domain/wire.rs", "encode_answer"),
)
ARMS = ("whole_file", "targeted", "resident_read", "old_map", "new_map", "old_rpc", "new_rpc",
        "old_context", "new_context", "evidence", "managed", "stream", "strict_stream")
TOKEN_DIGEST = "446a9538cb6c348e3516120d7c08b09f57c36495e2acfffe59a5bf8b0cfb1a2d"
OLD = "ddb18fe578bfdaebc02adb5a8e1af5edaa480f19"
TREES = {
    "dctx": "8ddc0ada41c2a8cded15e7ce93ab391d7eb5b8de3395084cacad6e8bb044af3b",
    "memchr-2.8.3": "fdfd0fe09f15903b90c8bd268e1de3b81de9090bcd95528ed1f3c163df528fc7",
    "regex-1.13.1": "310f8f8f2b7eef50eae49314f63ca201ef7cc3ef8c25aabd858e7716c893cf54",
    "serde_json-1.0.149": "61f4d740a8268fc4189657a726e1aadf093306c8909e206de4b406ca48600d75",
}


def tokenizer():
    import tiktoken
    cache = Path(os.environ["TIKTOKEN_CACHE_DIR"])
    bpe = cache / "fb374d419588a4632f3f557e76b4b70aebbca790"
    if not bpe.is_file() or digest(bpe) != TOKEN_DIGEST:
        raise ValueError("preload the pinned o200k_base vocabulary before benchmarking")
    enc = tiktoken.get_encoding("o200k_base")

    @lru_cache(maxsize=256)
    def count(body):
        return len(enc.encode_ordinary(body.decode("utf8")))
    return count


def expected(body, symbol):
    # Independent oracle limited to these pinned top-level Rust declarations.
    candidates = re.findall(rb"^pub fn " + re.escape(symbol.encode()) +
                            rb"(?=[<(]).*?^}$", body, re.M | re.S)
    if len(candidates) != 1:
        raise ValueError(f"ambiguous fixture {symbol}")
    return candidates[0]


def tree_digest(root):
    digest_tree = hashlib.sha256()
    files = 0
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise ValueError("use a regular source archive")
        if not path.is_file():
            continue
        files += 1
        for field in (path.relative_to(root).as_posix().encode(), path.read_bytes()):
            digest_tree.update(len(field).to_bytes(8, "big"))
            digest_tree.update(field)
    return {"files": files, "sha256": digest_tree.hexdigest()}


def check_inputs(cases):
    trees = {name: tree_digest(cases / name) for name in sorted({t[0] for t in TASKS})}
    if {name: info["sha256"] for name, info in trees.items()} != TREES:
        raise ValueError("unexpected project contents, rebuild clean fixtures using real_inputs.py")
    return trees


def verify(arm, output, source, gold, path, symbol):
    """Fail on a wrong, omitted or truncated answer, even when the process exited 0."""
    delivered = output
    if arm in ("stream", "strict_stream", "evidence", "managed"):
        reply = json.loads(output)
        if reply["status"] != "ready" or len(reply["fragments"]) != 1:
            raise ValueError("blocked or incomplete evidence")
        fragment = reply["fragments"][0]
        cite, = fragment["citations"]
        start, end = cite["start"], cite["end"]
        if source[start:end] != gold or (arm == "strict_stream" and reply["guarantee"] != "strict_live"):
            raise ValueError("span or guarantee mismatch")
        delivered = fragment["content"].encode()
        label = f"{path}:{cite['lines'][0]}-{cite['lines'][1]}\n".encode()
        success = delivered == label + gold
    elif arm == "excerpt":
        line = source[:source.index(gold)].count(b"\n") + 1
        end = line + gold.count(b"\n")
        success = output == f"{path}:{line}-{end}\n".encode() + gold
    elif arm.endswith("_rpc"):
        result = json.loads(json.loads(output)["result"]["output"])
        record, = result["records"]
        success = record["id"] == f"s:{path}#{symbol}" and record["source_utf8"].encode() == gold
    elif arm in ("targeted", "resident_read"):
        success = output == gold + b"\n"
    elif arm == "whole_file":
        success = output == source and gold in output
    else:
        success = gold in output and f"s:{path}#{symbol}".encode() in output
    if not success:
        raise ValueError(f"{arm} failed source oracle for {symbol}")
    return delivered


class Pipe:
    def __init__(self, binary, root, env, rpc):
        command = ["rpc"] if rpc else ["evidence", "--stdio"]
        self.process = subprocess.Popen([binary, *command], cwd=root, env=env, stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            hello = {"id": 0, "verb": "hello"} if rpc else {"id": "0", "op": "hello", "v": 1}
            result = json.loads(self.ask(hello))
            if ("result" not in result if rpc else result.get("status") != "ready"):
                raise ValueError("bad hello")
        except BaseException:
            self.close()
            raise

    def ask(self, query):
        self.process.stdin.write(json.dumps(query, separators=(",", ":")).encode() + b"\n")
        self.process.stdin.flush()
        if not select.select([self.process.stdout], [], [], 30)[0]:
            raise TimeoutError("local stream timed out")
        response = self.process.stdout.readline(1048577)
        if not response.endswith(b"\n"):
            raise ValueError("truncated stream")
        return response

    def close(self):
        self.process.stdin.close()
        try:
            if self.process.wait(timeout=5):
                raise ValueError("stream exited unsuccessfully")
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
            raise
        finally:
            self.process.stdout.close()


def measure(arm, root, path, symbol, old, new, temp, repeats, count):
    env = environment(temp / arm)
    source = (root / path).read_bytes()
    gold = expected(source, symbol)
    target = f"s:{path}#{symbol}"
    binary = old if arm.startswith("old_") else new
    command = {
        "whole_file": ["/bin/cat", path],
        "targeted": ["/usr/bin/sed", "-n", f"/^pub fn {symbol}[(<]/,/^}}$/p", path],
        "evidence": [new, "evidence", "--declaration", path, symbol],
        "excerpt": [new, "evidence", "--declaration", path, symbol, "--excerpt"],
        "managed": [new, "evidence", "--storage", "managed", "--declaration", path, symbol, "--explain"],
    }.get(arm, [binary, "map", "read", target])
    if arm.endswith("_context"):
        command = [binary, "context", target]
    rpc = arm.endswith("_rpc")
    query = packet(path)
    query["claims"][0]["symbol"] = symbol
    if arm == "strict_stream":
        query["source"]["mode"] = "strict_live"
    if rpc:
        query = {"id": 1, "verb": "read", "args": [target]}
    process = None
    samples = []
    first = None
    fallback = []
    try:
        for i in range(repeats + 1):
            start = time.perf_counter_ns()
            if arm == "resident_read":
                # Lower bound for a purpose-built, already-running local tool.
                output = expected((root / path).read_bytes(), symbol) + b"\n"
            elif rpc or arm.endswith("stream"):
                if process is None:
                    process = Pipe(binary, root, env, rpc)
                output = process.ask(query)
            else:
                result = subprocess.run(command, cwd=root, env=env, check=False,
                                        capture_output=True, timeout=30)
                output = result.stdout
                if result.returncode and (arm not in ("managed", "evidence") or
                                          json.loads(output).get("reason") != "incomplete"):
                    result.check_returncode()
            elapsed = time.perf_counter_ns() - start
            if arm == "managed" and not result.returncode and f"fact_hits={int(i > 0)}".encode() not in result.stderr.split():
                raise ValueError(f"{symbol} unexpected managed cache outcome")
            repair_ns = 0
            try:
                visible = verify(arm, output, source, gold, path, symbol)
            except ValueError:
                # Only this pinned public task has a known opaque parse. Never retry
                # access refusals. Include both replies and the independent read.
                if symbol != "to_value" or arm in ("targeted", "resident_read", "whole_file"):
                    raise
                if arm in ("managed", "evidence", "stream", "strict_stream"):
                    if json.loads(output).get("reason") != "incomplete":
                        raise
                elif b"pub fn to_value" not in output:
                    raise
                start = time.perf_counter_ns()
                repair = subprocess.check_output(["/usr/bin/sed", "-n", "/^pub fn to_value</,/^}$/p", path],
                                                 cwd=root, env=env, timeout=30)
                repair_ns = time.perf_counter_ns() - start
                verify("targeted", repair, source, gold, path, symbol)
                visible = output = output + repair
            fallback.append(repair_ns)
            if first is None:
                first = output
            if first != output:
                raise ValueError(f"response changed between calls for {arm} on {symbol}")
            samples.append(elapsed + repair_ns)
    finally:
        if process:
            process.close()
    return dict(arm=arm, cold_ns=samples[0], warm_ns=samples[1:], recovery_ns=fallback, output_tokens=count(output),
                excerpt_tokens=count(visible), output_bytes=len(output), source_tokens=count(gold),
                cache_bytes=sum(p.stat().st_size for p in Path(env["DCTX_CACHE_DIR"]).rglob("*")
                                if p.is_file()))


def summary(rows):
    out = {}
    for arm in sorted({r["arm"] for r in rows}):
        records = [r for r in rows if r["arm"] == arm]
        # Each block contains one sample of every task. Sum each task's median.
        timings = {}
        for state in ("cold", "warm"):
            def times(row):
                return [row["cold_ns"]] if state == "cold" else row["warm_ns"]
            values = [statistics.median(v for r in records if r["task"] == task for v in times(r))
                      for task in sorted({r["task"] for r in records})]
            timings[state + "_ms"] = round(sum(values) / 1e6, 3)
        once = [r for r in records if r["block"] == 0]
        out[arm] = dict(**timings, tokens=sum(r["output_tokens"] for r in once),
                        excerpt_tokens=sum(r["excerpt_tokens"] for r in once),
                        recovered=sum(any(r["recovery_ns"]) for r in once), tasks=len(once))
    return out


def repeats(binary, cases, count):
    """Measure an explicitly retained context, then restart without that history."""
    measurements = []
    with tempfile.TemporaryDirectory() as temp:
        for task, (project, path, symbol) in enumerate(TASKS):
            root = cases / project
            env = environment(Path(temp) / str(task))
            target = f"s:{path}#{symbol}"
            args = [binary, "context", target, target, "--session", "replay", "--dedupe", "--json"]
            def invoke():
                return subprocess.check_output(args, cwd=root, env=env, timeout=30).splitlines(keepends=True)
            first, repeated = invoke()
            reset, _ = invoke()
            full = json.loads(first)["chunks"]
            refs = json.loads(repeated)["chunks"]
            if (not full or first != reset or [r["id"] for r in refs] != [f["id"] for f in full]
                    or not all(c["ref"] and "content" not in c for c in refs)
                    or any(c["ref"] or "content" not in c for c in full)):
                raise ValueError("invalid reference or reset behavior")
            correct = expected((root / path).read_bytes(), symbol) in full[0]["content"].encode()
            measurements.append(dict(task=task, complete=correct, first=count(first),
                                     repeated=count(repeated), reset=count(reset)))
    return measurements


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("old", "new", "cases", "output"):
        parser.add_argument("--" + key, required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--excerpt", action="store_true", help="also measure the cited text CLI")
    parser.add_argument("--blocks", default=3, type=int, choices=range(1, 21))
    parser.add_argument("--warm", default=5, type=int, choices=range(1, 31))
    args = parser.parse_args()
    binaries = [args.old.resolve(strict=True), args.new.resolve(strict=True)]
    metadata = {}
    for name, binary, revision in zip(("old", "new"), binaries, (OLD, args.revision)):
        version = subprocess.check_output([binary, "--version"], text=True).strip()
        check_revision(version, revision)
        metadata[name] = dict(revision=revision, version=version, sha256=digest(binary))
    if args.output.resolve() in binaries:
        parser.error("output overlaps an executable")
    count = tokenizer()
    trees = check_inputs(args.cases)
    rows, inputs = [], {}
    randomizer = random.Random(1701)
    for block in range(args.blocks):
        tasks = list(enumerate(TASKS))
        randomizer.shuffle(tasks)
        for task, (name, path, symbol) in tasks:
            root = (args.cases / name).resolve(strict=True)
            fingerprint = digest(root / path)
            key = name + "/" + path
            if inputs.setdefault(key, fingerprint) != fingerprint:
                raise ValueError("input changed")
            arms = list(ARMS) + (["excerpt"] if args.excerpt else [])
            randomizer.shuffle(arms)
            with tempfile.TemporaryDirectory() as temp:
                for arm in arms:
                    result = measure(arm, root, path, symbol, *binaries, Path(temp), args.warm, count)
                    rows.append(dict(block=block, task=task, project=name, **result))
            print(block, task, name, symbol, flush=True)
    dedupe = {name: repeats(exe, args.cases, count) for name, exe in zip(("old", "new"), binaries)}
    if any(digest(exe) != metadata[name]["sha256"] for name, exe in zip(("old", "new"), binaries)):
        raise ValueError("binary changed during measurement")
    if any(tree_digest(args.cases / name) != old for name, old in trees.items()):
        raise ValueError("corpus changed during measurement")
    report = dict(platform=platform.system(), arch=platform.machine(), tokenizer="o200k_base", trees=trees,
                  binaries=metadata, inputs=inputs, tasks=TASKS, rows=rows, summary=summary(rows),
                  dedupe=dedupe)
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(json.dumps(report["summary"], indent=2))


if __name__ == "__main__":
    main()
