#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Name-only paired trials. Stdlib only, Python 3.9+. Never record source text."""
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


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inventory(root):
    digest = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise ValueError("unexpected link")
        if path.is_file():
            for value in (path.relative_to(root).as_posix().encode(), path.read_bytes()):
                digest.update(len(value).to_bytes(8, "big"))
                digest.update(value)
    return digest.hexdigest()


def answer(root, path, name):
    hits = re.findall(rb"^pub fn " + re.escape(name.encode()) + rb"(?=[<(]).*?^}$",
                      (root / path).read_bytes(), re.M | re.S)
    if len(hits) != 1:
        raise ValueError("ambiguous oracle")
    return path.encode() + b"\n" + hits[0] + b"\n"


def describe(binary):
    return dict(sha256=sha(binary),
                version=subprocess.check_output([binary, "--version"], text=True).splitlines()[0])


def search(rg, name, root, env, single=False):
    pattern = f"^pub fn {name}[(<]"
    def call(args):
        return subprocess.check_output(args, cwd=root, env=env, timeout=10)
    flags = ["-j1"] if single else []
    path = call([rg, *flags, "--no-config", "--no-ignore", "--color=never", "-l", "-g", "*.rs", pattern, "src"])
    file, = path.decode().splitlines()
    return path + call(["/usr/bin/sed", "-n", f"/{pattern}/,/^}}$/p", file])


def measure(arm, root, name, gold, tools, warm):
    with tempfile.TemporaryDirectory() as home:
        env = dict(HOME=home, TMPDIR=home, XDG_CONFIG_HOME=home, XDG_CACHE_HOME=home,
                   DCTX_CACHE_DIR=home + "/cache", NO_COLOR="1", LC_ALL="C", DCTX_AUTO_CLEAN="0")
        binary = tools["dctx"]
        command = [binary, "evidence", "--find-fn", "src", name]
        proc = None
        observations = []
        try:
            for i in range(warm + 1):
                started = time.perf_counter_ns()
                if arm in ("rg", "rg1"):
                    got = search(tools["rg"], name, root, env, single=arm == "rg1")
                elif arm == "cli":
                    got = subprocess.check_output(command, cwd=root, env=env, timeout=10)
                else:
                    if not i:
                        flags = ["--" + arm] if arm in ("signature", "facts") else []
                        proc = subprocess.Popen([binary, "evidence", "--find-stdio", "src", *flags], cwd=root,
                                                env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
                    proc.stdin.write(name.encode() + b"\n")
                    proc.stdin.flush()
                    if not select.select([proc.stdout], [], [], 10)[0]:
                        raise TimeoutError(arm)
                    record = json.loads(proc.stdout.readline(2 << 20))
                    if arm == "facts":
                        got = (record["path"], record["parameters"], record["start"],
                               record["body_start"], record["end"])
                    else:
                        field = "signature" if arm == "signature" else "body"
                        got = (record["path"] + "\n" + record[field] + "\n").encode()
                elapsed = time.perf_counter_ns() - started
                if got != gold:
                    raise ValueError(f"{arm} returned a wrong answer for {name}")
                observations.append(elapsed)
        finally:
            if proc:
                proc.stdin.close()
                proc.stdout.close()
                try:
                    if proc.wait(timeout=5):
                        raise RuntimeError("session failed")
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
                    raise
    return observations


def aggregate(rows):
    results = {}
    tasks = sorted({row["task"] for row in rows})
    for arm in sorted({row["arm"] for row in rows}):
        groups = [[row["ns"] for row in rows if row["task"] == task and row["arm"] == arm] for task in tasks]
        cold = [statistics.median(v[0] for v in group) for group in groups]
        warm = [statistics.median(t for v in group for t in v[1:]) for group in groups]
        results[arm] = dict(cold_ms=round(sum(cold)/1e6, 3), warm_ms=round(sum(warm)/1e6, 3))
    return results


def conditions():
    return dict(cores=os.cpu_count(), load=[round(v, 2) for v in os.getloadavg()],
                platform=platform.system(), arch=platform.machine(), release=platform.release())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("dctx", "rg", "cases", "manifest", "output"):
        parser.add_argument("--"+key, required=True, type=Path)
    parser.add_argument("--stream", action="store_true")
    parser.add_argument("--signature", action="store_true")
    parser.add_argument("--single", action="store_true", help="also measure ripgrep with one thread")
    parser.add_argument("--facts", action="store_true", help="check parsed counts in the registered cases")
    parser.add_argument("--blocks", type=int, default=5, choices=range(1, 21))
    parser.add_argument("--warm", type=int, default=5, choices=range(1, 11))
    args = parser.parse_args()
    tools = {arm: getattr(args, arm).resolve(strict=True) for arm in ("rg", "dctx")}
    tools["sed"] = Path("/usr/bin/sed")
    if args.output.exists() or args.cases.resolve() in args.output.resolve().parents:
        parser.error("use a new report path outside the corpus")
    fixture = json.loads(args.manifest.read_text())
    def provenance():
        trees = {key: inventory(args.cases / key) for key in fixture["trees"]}
        if trees != {key: val["sha256"] for key, val in fixture["trees"].items()}:
            raise ValueError("unexpected corpus")
        return dict(trees=trees, rg=describe(tools["rg"]), dctx=describe(tools["dctx"]),
                    sed=sha(tools["sed"]), harness=sha(Path(__file__)), manifest=sha(args.manifest))
    metadata = provenance()
    before = conditions()
    rng = random.Random(1701)
    rows = []
    for block in range(args.blocks):
        tasks = list(enumerate(fixture["tasks"]))
        rng.shuffle(tasks)
        for task, (project, path, name) in tasks:
            root = (args.cases / project).resolve()
            gold = answer(root, path, name)
            arms = ["rg", "cli"] + (["stream"] if args.stream else [])
            if args.signature:
                arms.append("signature")
            if args.single:
                arms.append("rg1")
            if args.facts:
                arms.append("facts")
            rng.shuffle(arms)
            for arm in arms:
                # Only for the frozen fixtures. Their signatures contain no brace.
                target = gold.partition(b"{")[0].rstrip() + b"\n" if arm == "signature" else gold
                if arm == "facts":
                    body = gold.split(b"\n", 1)[1][:-1]
                    start = (root / path).read_bytes().index(body)
                    target = (path, fixture["counts"][task], start, start + body.index(b"{"), start + len(body))
                times = measure(arm, root, name, target, tools, args.warm)
                rows.append(dict(task=task, block=block, arm=arm, ns=times))
    after = conditions()
    if metadata != provenance():
        raise ValueError("inputs changed")
    result = dict(before=before, after=after, inputs=metadata, rows=rows, summary=aggregate(rows))
    with args.output.open("x") as out:
        json.dump(result, out, sort_keys=True, separators=(",", ":"))
        out.write("\n")
    print(result["summary"])


if __name__ == "__main__":
    main()
