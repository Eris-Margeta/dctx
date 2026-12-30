# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Account for every attempted task and resample matched tasks within a project."""
import itertools
from math import ceil
import random
from statistics import median

ARMS = ("rg", "stream", "signature")


def cost(usage):
    # USD 0.05 and 0.15 per million. No discount for a repeated prompt.
    if not usage or any(type(call[field]) is not int or call[field] <= 0
                        for call in usage for field in ("prompt", "completion")):
        raise ValueError("missing usage")
    return sum(50 * call["prompt"] + 150 * call["completion"] for call in usage)


def report(rows, tasks):
    if (len(tasks) != 30 or len(rows) != 270 or
            {(r["task"], r["arm"], r["repeat"]) for r in rows} !=
            set(itertools.product(range(30), ARMS, range(3)))):
        raise ValueError("incomplete or duplicated trial")
    projects = sorted({t[0] for t in tasks})
    strata = [[i for i, t in enumerate(tasks) if t[0] == p] for p in projects]
    if list(map(len, strata)) != [10] * 3:
        raise ValueError("unexpected project distribution")
    totals, paired = {}, {}
    for arm in ARMS:
        data = [r for r in rows if r["arm"] == arm]
        accepted = sum(r["accepted"] for r in data)
        for r in data:
            if len(r["calls"]) != 1 + r["tool_requested"] or (r["accepted"] and not r["cited"]):
                raise ValueError("inconsistent attempt")
        prompt, generated = [sum(c[k] for r in data for c in r["calls"])
                             for k in ("prompt", "completion")]
        nd = sum(cost(r["calls"]) for r in data)
        times = sorted(r["elapsed_ns"] for r in data)
        cited = sum(r["cited"] for r in data)
        totals[arm] = dict(prompt=prompt, completion=generated, nano_usd=nd,
                           per_attempt=nd / len(data), per_accepted=nd / accepted if accepted else None,
                           accepted=accepted, cited=cited, attempts=len(data),
                           p95_ns=times[ceil(.95 * len(times)) - 1], median_ns=median(times),
                           elapsed_ns=sum(times), median_citation_recall=median(int(r["cited"]) for r in data))
        paired[arm] = []
        for i in range(len(tasks)):
            group = [r for r in data if r["task"] == i]
            paired[arm].append((sum(cost(r["calls"]) for r in group),
                                sum(r["accepted"] for r in group)))
    rng = random.Random(29)
    ratios, deltas = {a: [] for a in ARMS[1:]}, {a: [] for a in ARMS[1:]}
    for _ in range(10000):
        ids = [rng.choice(project) for project in strata for _ in project]
        def sample(arm):
            return (sum(paired[arm][i][0] for i in ids), sum(paired[arm][i][1] for i in ids))
        control, wins = sample("rg")
        for arm in ARMS[1:]:
            price, successes = sample(arm)
            deltas[arm].append((successes - wins) / 90)
            if successes and wins:
                ratios[arm].append(price * wins / (control * successes))
    def interval(values):
        if len(values) != 10000:
            return None
        ordered = sorted(values)
        return [ordered[249], ordered[9749]]
    for arm in ARMS[1:]:
        item, ref = totals[arm], totals["rg"]
        bounds = item["cost_ratio_ci95"] = interval(ratios[arm])
        diff = item["acceptance_delta_ci95"] = interval(deltas[arm])
        item["passes_numeric_gate"] = bool(bounds and bounds[1] <= .85 and diff[0] >= -.02
              and item["median_citation_recall"] >= ref["median_citation_recall"]
              and item["p95_ns"] <= 1.10 * ref["p95_ns"])
    return totals
