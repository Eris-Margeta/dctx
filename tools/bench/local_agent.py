#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Run the registered two-turn agent on frozen public source with local llama.cpp only."""
import argparse
import http.client
import json
from pathlib import Path
import subprocess
import tempfile
import time

from agent_cases import cases
from agent_score import ARMS, report
from find_compare import answer, conditions, describe, search, sha

WEIGHTS = "9465e63a22add5354d9bb4b99e90117043c7124007664907259bd16d043bb031"
MODEL = "Qwen3-0.6B-Q8_0"
PORT = 19279
SETTINGS = dict(model=MODEL, temperature=0, seed=29, max_tokens=48, cache_prompt=False,
                chat_template_kwargs={"enable_thinking": False})


def request(route, payload=None):
    con = http.client.HTTPConnection("127.0.0.1", PORT, timeout=60)
    try:
        if payload is None:
            con.request("GET", route)
        else:
            con.request("POST", route, json.dumps(payload), {"Content-Type": "application/json"})
        response = con.getresponse()
        if response.status != 200:
            raise RuntimeError(f"local inference failed, HTTP {response.status}")
        return json.loads(response.read(2 << 20))
    finally:
        con.close()


def generate(messages, grammar):
    result = request("/v1/chat/completions", dict(SETTINGS, messages=messages, grammar=grammar))
    usage = result["usage"]
    choice, = result["choices"]
    message = choice["message"]
    if (result["model"] != MODEL or message.get("reasoning_content") or
            usage.get("completion_tokens_details", {}).get("reasoning_tokens", 0) or
            usage.get("prompt_tokens_details", {}).get("cached_tokens", 0) or
            result["timings"]["cache_n"] != 0 or
            usage["prompt_tokens"] + usage["completion_tokens"] != usage["total_tokens"]):
        raise ValueError("unexpected inference settings or accounting")
    return message["content"], dict(prompt=usage["prompt_tokens"], completion=usage["completion_tokens"],
                                    finish=choice["finish_reason"])


def lookup(arm, root, name, tools, env):
    if arm == "rg":
        return search(tools["rg"], name, root, env)
    signature = arm == "signature"
    flags = ["--signature"] if signature else []
    # One fresh stream per trial. Include startup, framing and teardown.
    data = subprocess.check_output([tools["dctx"], "evidence", "--find-stdio", "src", *flags],
                                  cwd=root, input=name.encode() + b"\n", timeout=10, env=env)
    result = json.loads(data)
    return (result["path"] + "\n" + result["signature" if signature else "body"] + "\n").encode()


def attempt(arm, root, path, name, count, tools, gold):
    with tempfile.TemporaryDirectory() as home:
        env = dict(HOME=home, TMPDIR=home, XDG_CONFIG_HOME=home, XDG_CACHE_HOME=home,
                   DCTX_CACHE_DIR=home + "/cache", NO_COLOR="1", LC_ALL="C", DCTX_AUTO_CLEAN="0")
        start = time.perf_counter_ns()
        messages = [
            dict(role="system", content="Follow instructions exactly."),
            dict(role="user", content=f"Rust lookup. Output only this function name:\n{name}"),
        ]
        tool, first = generate(messages, "root ::= [a-zA-Z_] [a-zA-Z_0-9]*")
        requested = tool == name and first["finish"] == "stop"
        calls = [first]
        cited = accepted = False
        tool_ns = size = 0
        if requested:
            then = time.perf_counter_ns()
            # Never pass free-form generated text to a command.
            data = lookup(arm, root, name, tools, env)
            tool_ns = time.perf_counter_ns() - then
            if data != gold:
                raise ValueError("wrong evidence")
            size = len(data)
            messages.extend([
                dict(role="assistant", content=tool),
                dict(role="user", content="Give the file path and how many arguments the function takes. "
                     "Ignore generic type parameters.\n\n" + data.decode()),
            ])
            result, second = generate(messages,
                r'root ::= "path: src/" [a-zA-Z0-9_/-]+ ".rs" "\narguments: " [0-9]')
            calls.append(second)
            cited = result.partition("\n")[0] == f"path: {path}"
            accepted = result == f"path: {path}\narguments: {count}" and second["finish"] == "stop"
        return dict(elapsed_ns=time.perf_counter_ns()-start, calls=calls, tool_requested=requested,
                    tool_ns=tool_ns, bytes=size, accepted=accepted, cited=cited)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("dctx", "rg", "cases", "output", "weights", "server"):
        parser.add_argument("--"+key, type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists() or args.cases.resolve() in args.output.resolve().parents:
        parser.error("use a new report path outside the corpus")
    tools = {arm: getattr(args, arm).resolve(strict=True) for arm in ("rg", "dctx", "server")}
    fixture = cases(args.cases)
    if sha(args.weights) != WEIGHTS:
        raise ValueError("wrong model")
    props = request("/props")
    if (props["model_alias"] != MODEL or Path(props["model_path"]).resolve() != args.weights.resolve()
            or props["total_slots"] != 1):
        raise ValueError("wrong server")
    metadata = {k: describe(path) for k, path in tools.items() if k != "server"}
    metadata.update(weights=WEIGHTS, settings=SETTINGS, harness=sha(Path(__file__)),
                    sed=sha(Path("/usr/bin/sed")), server_sha256=sha(tools["server"]),
                    build=props["build_info"], before=conditions())
    rows = []
    # Persist completed attempts separately. Never silently replace or retry failed trials.
    with args.output.with_suffix(".jsonl").open("x") as ledger:
        for i, (project, path, name) in enumerate(fixture["tasks"]):
            root = (args.cases / project).resolve()
            body = answer(root, path, name)
            for repeat in range(3):
                for arm in ARMS[repeat:] + ARMS[:repeat]:
                    gold = body if arm != "signature" else body.partition(b"{")[0].rstrip() + b"\n"
                    row = attempt(arm, root, path, name, fixture["counts"][i], tools, gold)
                    row.update(arm=arm, task=i, repeat=repeat)
                    rows.append(row)
                    print(json.dumps(row), file=ledger, flush=True)
            print(f"{len(rows)}/270 trials", flush=True)
    if fixture != cases(args.cases):
        raise ValueError("corpus changed")
    metadata["after"] = conditions()
    totals = report(rows, fixture["tasks"])
    with args.output.open("x") as out:
        json.dump(dict(inputs=metadata, fixture=fixture, rows=rows, summary=totals),
                  out, separators=(",", ":"), sort_keys=True)
        out.write("\n")
    print(totals)


if __name__ == "__main__":
    main()
