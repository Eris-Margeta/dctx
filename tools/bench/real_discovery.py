#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Name-only discovery with public fixtures. Report wrong answers and charge the independent retry."""
from pathlib import Path
import argparse
import json
import platform
import random
import shutil
import subprocess
import tempfile
import time

from real_projects import (TASKS, OLD, check_inputs, check_revision, digest, environment, expected,
                           summary, tokenizer, tree_digest)


def discover(root, symbol, env, rg):
    pattern = f"^pub fn {symbol}[(<]"
    paths = subprocess.check_output(
        [rg, "--no-config", "--no-ignore", "--color=never", "-l", "-g", "*.rs", pattern, "src"],
        cwd=root, env=env, timeout=30)
    path, = paths.decode().splitlines()
    result = subprocess.check_output(["/usr/bin/sed", "-n", f"/{pattern}/,/^}}$/p", path],
                                     cwd=root, env=env, timeout=30)
    return path, paths + result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("old", "new", "cases", "output"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--revision", required=True)
    args = parser.parse_args()
    rg = shutil.which("rg")
    if rg is None:
        parser.error("ripgrep required")
    metadata = {}
    tools = {"old": args.old.resolve(), "new": args.new.resolve(), "rg": Path(rg)}
    if args.output.resolve() in tools.values():
        parser.error("output overlaps a tool")
    for arm, tool in tools.items():
        version = subprocess.check_output([tool, "--version"], text=True).splitlines()[0]
        if arm != "rg":
            check_revision(version, OLD if arm == "old" else args.revision)
        metadata[arm] = dict(version=version, sha256=digest(tool))
    count = tokenizer()
    trees = check_inputs(args.cases)
    rows = []
    rng = random.Random(1701)
    for block in range(3):
        tasks = list(enumerate(TASKS))
        rng.shuffle(tasks)
        for task, (name, path, symbol) in tasks:
            root = (args.cases / name).resolve()
            gold = expected((root / path).read_bytes(), symbol)
            arms = list(tools)
            rng.shuffle(arms)
            for arm in arms:
                with tempfile.TemporaryDirectory() as work:
                    env = environment(Path(work) / arm)
                    samples, recovery = [], []
                    for i in range(4):
                        began = time.perf_counter_ns()
                        repair = 0
                        if arm == "rg":
                            found, raw = discover(root, symbol, env, rg)
                            if found != path or gold not in raw:
                                raise ValueError(f"unverified shell discovery of {symbol}")
                        else:
                            result = subprocess.run([tools[arm], "context", symbol], cwd=root,
                                                    capture_output=True, timeout=30, env=env, check=False)
                            if result.returncode not in (0, 1):
                                result.check_returncode()
                            raw = result.stdout
                            if result.returncode or gold not in raw or f"s:{path}#{symbol}".encode() not in raw:
                                restart = time.perf_counter_ns()
                                found, corrected = discover(root, symbol, env, rg)
                                if found != path or gold not in corrected:
                                    raise ValueError(f"unverified fallback for {symbol}")
                                raw += corrected
                                repair = time.perf_counter_ns() - restart
                        samples.append(time.perf_counter_ns() - began)
                        recovery.append(repair)
                        if i and previous != raw:
                            raise ValueError("answer changed on repeat")
                        previous = raw
                    rows.append(dict(block=block, task=task, project=name, arm=arm,
                                     cold_ns=samples[0], warm_ns=samples[1:], recovery_ns=recovery,
                                     output_tokens=count(raw), excerpt_tokens=count(raw)))
    if any(digest(exe) != metadata[name]["sha256"] for name, exe in tools.items()):
        raise ValueError("tool changed during measurement")
    if any(tree_digest(args.cases / name) != old for name, old in trees.items()):
        raise ValueError("corpus changed during measurement")
    report = dict(tools=metadata, summary=summary(rows), rows=rows, tasks=TASKS, trees=trees,
                  tokenizer="o200k_base", platform=platform.system(), arch=platform.machine())
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(report["summary"])


if __name__ == "__main__":
    main()
