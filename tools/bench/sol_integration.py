#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Opt-in public-corpus Sol study. See sol-plan.md. Never record prompts, paths or model prose."""
import argparse
import json
import os
from pathlib import Path
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

from agent_cases import cases
from find_compare import answer, describe, sha

PLAN = Path(__file__).with_name("sol-plan.md")
MODEL = "gpt-6.2-sol"
ARM = ("rg", "signature")
USAGE = ("input_tokens", "cached_input_tokens", "output_tokens", "reasoning_output_tokens")
PROMPT = """Run exactly ./observe once. Use no other command or tool. It returns ten numbered Rust
function observations, each with a file path and declaration. For each in order, identify
its exact relative file path and number of function arguments, excluding generic type
parameters. Final answer only a JSON array of 10 [path, argument_count] pairs. No Markdown."""
# The only executable offered by the experiment. No arguments come from generated text.
OBSERVER = r'''
import json, os, subprocess
def observe(home):
    env = dict(HOME=home, TMPDIR=home, XDG_CONFIG_HOME=home, XDG_CACHE_HOME=home,
               DCTX_CACHE_DIR=home + "/cache", NO_COLOR="1", LC_ALL="C", DCTX_AUTO_CLEAN="0")
    def run(cmd, data=None):
        return subprocess.check_output(cmd, cwd="tree", env=env, input=data, timeout=10)
    if arm == "rg":
        for i, name in enumerate(names):
            rx = "^pub fn " + name + "[(<]"
            path, = run([binary, "--no-config", "--no-ignore", "--color=never", "-l",
                         "-g", "*.rs", rx, "src"]).decode().splitlines()
            body = run(["/usr/bin/sed", "-n", "/" + rx + "/,/^}$/p", path]).decode()
            print(i, path + "\n" + body, end="")
    else:
        data = run([binary, "evidence", "--find-stdio", "src", "--" + arm],
                   ("\n".join(names) + "\n").encode())
        for i, line in enumerate(data.splitlines()):
            obj = json.loads(line)
            value = obj["signature"] if arm == "signature" else obj["parameters"]
            print(i, obj["path"] + "\n" + str(value))
observe(os.path.abspath(".isolated"))
'''


def schedule(projects):
    for r in range(3):
        for i, project in enumerate(projects):
            for arm in (ARM[::-1] if (i + r) % 2 else ARM):
                yield r, project, arm


def charge(usage, cached=True):
    """Integer tenths of a microdollar. Output includes reasoning."""
    if any(type(usage.get(k)) is not int or usage[k] < 0 for k in USAGE):
        raise ValueError("missing or invalid usage")
    if (usage["cached_input_tokens"] > usage["input_tokens"]
            or usage["reasoning_output_tokens"] > usage["output_tokens"]
            or usage.get("cache_write_input_tokens", 0) != 0):
        raise ValueError("unexpected usage accounting")
    hit = usage["cached_input_tokens"] if cached else 0
    return 20 * (usage["input_tokens"] - hit) + hit + 100 * usage["output_tokens"]


def score(events, expected, observation):
    done, = [e for e in events if e["type"] == "turn.completed"]
    usage = done["usage"]
    charge(usage)
    items = [e["item"] for e in events if e["type"] == "item.completed"]
    cmds = [i for i in items if i["type"] == "command_execution"]
    messages = [i["text"] for i in items if i["type"] == "agent_message"]
    valid = (len(cmds) == 1 and cmds[0]["exit_code"] == 0
             and shlex.split(cmds[0]["command"]) in (["./observe"],
                 ["/bin/zsh", "-lc", "./observe"], ["/bin/bash", "-lc", "./observe"])
             and cmds[0]["aggregated_output"].strip() == observation.strip()
             and all(i["type"] in ("agent_message", "command_execution", "tool_call", "reasoning")
                     for i in items))
    try:
        replies = json.loads(messages[-1]) if messages else []
    except ValueError:
        replies = []
    paired = type(replies) is list and len(replies) == len(expected)
    def grade(idx, pair):
        entry = replies[idx] if paired else None
        cited = valid and type(entry) is list and len(entry) == 2 and entry[0] == pair[0]
        return [cited, cited and type(entry[1]) is int and entry[1] == pair[1]]
    return dict(tool_ok=valid, grades=[grade(i, p) for i, p in enumerate(expected)],
                usage={k: usage[k] for k in USAGE})


def summary(rows):
    out = {}
    for arm in ARM:
        sample = [r for r in rows if r["arm"] == arm]
        grades = [pair for r in sample for pair in r["grades"]]
        accepted = sum(pair[1] for pair in grades)
        cost = sum(charge(r["usage"]) for r in sample)
        out[arm] = dict(sessions=len(sample), observations=sum(r["tool_ok"] for r in sample),
                        answers=len(grades), accepted=accepted, cited=sum(p[0] for p in grades),
                        total_tokens={k: sum(r["usage"][k] for r in sample) for k in USAGE},
                        usd=cost/1e7, usd_per_accepted=cost/1e7/accepted if accepted else None,
                        uncached_usd=sum(charge(r["usage"], False) for r in sample)/1e7,
                        median_ms=statistics.median(r["ms"] for r in sample),
                        elapsed_ms=sum(r["ms"] for r in sample))
    return out


def prepare(folder, tools, root, questions, arm):
    names = [name for _, name, _ in questions]
    binary = tools["rg" if arm == "rg" else "dctx"]
    script = folder / "observe"
    (folder / ".isolated").mkdir()
    script.write_text("#!" + sys.executable + "\n" +
                      f"names={names!r}; arm={arm!r}; binary={str(binary)!r}\n" + OBSERVER)
    script.chmod(0o700)
    got = subprocess.check_output(["./observe"], cwd=folder, text=True, timeout=40)
    expected = []
    for i, (path, name, count) in enumerate(questions):
        source = answer(root, path, name).decode()
        if arm == "facts":
            source = f"{path}\n{count}\n"
        elif arm == "signature":
            source = source.split("{", 1)[0].rstrip() + "\n"
        expected.append(f"{i} " + source)
    if got != "".join(expected):
        raise ValueError("unexpected observation, refusing inference")
    return got


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--allow-cloud", action="store_true", help="explicitly send pinned public fixtures")
    args = parser.parse_args()
    fixture = cases(args.corpus)
    tools = dict(rg=Path(shutil.which("rg")).resolve(), dctx=args.binary.resolve())
    projects = {}
    for (project, path, name), count in zip(fixture["tasks"], fixture["counts"]):
        projects.setdefault(project, []).append((path, name, count))
    report = dict(plan=sha(PLAN), cases=fixture["plan"], harness=sha(Path(__file__)),
                  model=MODEL, effort="low", trees=fixture["trees"], rows=[],
                  tools={k: describe(v) for k, v in tools.items()}, sed=sha(Path("/usr/bin/sed")))
    env = {k: v for k, v in os.environ.items() if k not in ("OPENAI_API_KEY", "CODEX_API_KEY")}
    if args.allow_cloud:
        auth = subprocess.run(["codex", "login", "status"], capture_output=True, text=True, env=env, check=True)
        if "Logged in using ChatGPT" not in auth.stdout + auth.stderr:
            sys.exit("requires ChatGPT authentication")
        report["codex"] = subprocess.check_output(["codex", "--version"], env=env, text=True).strip()
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        # Revalidate a separate copy before any inference. No private project paths in the prompt.
        copy = root / "pinned"
        for project in fixture["trees"]:
            shutil.copytree(args.corpus / project, copy / project, symlinks=True)
        if cases(copy) != fixture:
            raise ValueError("corpus changed")
        prepared = {}
        for project, questions in projects.items():
            for arm in (*ARM, "facts"):
                folder = root / project / arm
                folder.mkdir(parents=True)
                shutil.copytree(copy / project, folder / "tree")
                prepared[project, arm] = (folder, prepare(folder, tools, copy / project, questions, arm))
        report["facts_verified"] = len(fixture["tasks"])
        if not args.allow_cloud:
            print("Local oracle checks passed. Cloud disabled.")
            return
        with args.output.open("x") as stream:
            for r, project, arm in schedule(projects):
                folder, observation = prepared[project, arm]
                start = time.perf_counter_ns()
                proc = subprocess.run(["codex", "exec", "--ignore-user-config", "--ephemeral",
                    "--skip-git-repo-check", "--no-read-memories", "--no-subagents", "--web-search",
                    "disabled", "--sandbox", "read-only", "--effort", "low", "-m", MODEL, "--json",
                    PROMPT], stdin=subprocess.DEVNULL, capture_output=True, text=True,
                    cwd=folder, timeout=150, env=env)
                ms = round((time.perf_counter_ns() - start) / 1e6)
                events = [json.loads(line) for line in proc.stdout.splitlines()]
                if proc.returncode or any(e["type"] in ("model.rerouted", "turn.failed") for e in events):
                    sys.exit("incomplete trial, do not claim costs")
                row = score(events, [(p, c) for p, _, c in projects[project]], observation)
                row.update(arm=arm, round=r, project=project, ms=ms, bytes=len(observation.encode()))
                report["rows"].append(row)
                print(r, project, arm, ms, row["tool_ok"], sum(g[1] for g in row["grades"]), flush=True)
                stream.seek(0)
                json.dump(report, stream, indent=1)
                stream.truncate()
                stream.flush()
            report["summary"] = summary(report["rows"])
            stream.seek(0)
            json.dump(report, stream, indent=1)
            stream.write("\n")
            stream.truncate()
            print(json.dumps(report["summary"]))


if __name__ == "__main__":
    main()
