#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Materialize the registered tasks from pinned public trees without copying source."""
import json
from pathlib import Path
import re
import sys

from find_compare import inventory, answer, sha

PLAN = Path(__file__).with_name("agent-plan.md")
BASE = PLAN.parents[2] / "docs/research/real-v1/macos.json"


def cases(root):
    base = json.loads(BASE.read_text())
    tasks, counts = [], []
    for project, fixture in base["trees"].items():
        if inventory(root / project) != fixture["sha256"]:
            raise ValueError("unexpected project contents")
    for line in PLAN.read_text().splitlines():
        if not re.match(r"\| (dctx|memchr|serde_json) \|", line):
            continue
        _, project, body, _ = line.split("|")
        key, = [name for name in base["trees"] if name.split("-")[0] == project.strip()]
        place = root / key
        for item in body.split(","):
            symbol, count = item.split()
            pattern = re.compile(rb"^pub fn " + re.escape(symbol.encode()) + rb"[(<]", flags=re.M)
            path, = [p.relative_to(place).as_posix() for p in (place / "src").rglob("*.rs")
                     if pattern.search(p.read_bytes())]
            answer(place, path, symbol)
            tasks.append([key, path, symbol])
            counts.append(int(count))
    if len(set(map(tuple, tasks))) != 30 or len(tasks) != 30 or any(t in base["tasks"] for t in tasks):
        raise ValueError("task overlap or incorrect count")
    return dict(plan=sha(PLAN), trees=base["trees"], tasks=tasks, counts=counts)


if __name__ == "__main__":
    print(json.dumps(cases(Path(sys.argv[1])), indent=2))
