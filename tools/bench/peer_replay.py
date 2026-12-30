#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Compare independent workers over operator-supplied stdio, with a dropped response."""
import argparse
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile

ORIGINAL = "pub fn example() -> u32 { 41 }\n"
EDIT = ORIGINAL.replace("41", "42")


def require(ok, label):
    if not ok:
        raise ValueError(label)


def ask(proc, data):
    line = json.dumps(data, separators=(",", ":")).encode() + b"\n"
    proc.stdin.write(line)
    proc.stdin.flush()
    if not select.select([proc.stdout], [], [], 30)[0]:
        raise TimeoutError("peer timeout")
    reply = proc.stdout.readline(2 << 20)
    require(reply.endswith(b"\n"), "peer exited or frame truncated")
    return json.loads(reply)


def stop(proc):
    proc.stdin.close()
    try:
        require(proc.wait(timeout=10) == 0, "peer failed")
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
        raise
    finally:
        proc.stdout.close()


def packet(pin):
    source = {"mode": "strict_live"}
    if pin:
        source["pin"] = pin
    return dict(v=1, op="packet", id="q1", source=source, delivery="full",
                claims=[dict(id="a", kind="declaration", path="src/lib.rs", symbol="example")],
                limits=dict(wire_bytes=8192, expanded_bytes=8192))


def serve(binary):
    # The controller supplies only an action and pin. No paths, executable
    # commands or file contents are accepted from the connection.
    with tempfile.TemporaryDirectory() as work:
        root = Path(work) / "fixture"
        (root / "src").mkdir(parents=True)
        file = root / "src/lib.rs"
        file.write_text(ORIGINAL)
        env = dict(HOME=work, XDG_CONFIG_HOME=work, DCTX_CACHE_DIR=work+"/cache",
                   DCTX_AUTO_CLEAN="0", NO_COLOR="1", TMPDIR=work, LC_ALL="C")
        def start():
            proc = subprocess.Popen([binary, "evidence", "--stdio"], cwd=root, env=env,
                                    stdin=subprocess.PIPE, stdout=subprocess.PIPE)
            require(ask(proc, dict(v=1, op="hello", id="h"))["status"] == "ready", "handshake")
            return proc
        proc = start()
        try:
            for _ in range(32):
                data = sys.stdin.buffer.readline(2048)
                if not data:
                    return
                require(data.endswith(b"\n"), "frame too long")
                op, pin = json.loads(data)
                require(op in ("read", "edit", "drop", "deny", "restart"), "invalid controller input")
                if op == "edit":
                    file.write_text(EDIT)
                if op == "deny":
                    (root / ".dctxignore").write_text("src/lib.rs\n")
                if op == "restart":
                    stop(proc)
                    proc = start()
                reply = ask(proc, packet(pin))
                if op == "drop":
                    require(reply.get("status") == "ready", "loss before execution")
                    proc.kill()
                    proc.wait(timeout=5)
                    proc.stdin.close()
                    proc.stdout.close()
                    proc = start()
                    reply = {"lost": True}
                print(json.dumps(reply, separators=(",", ":"), sort_keys=True), flush=True)
        finally:
            if proc.poll() is None:
                stop(proc)


def compare(local, remote):
    peers = []
    try:
        for command in (local, remote):
            peers.append(subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE))
        here, there = peers
        initial = ask(here, ["read", None])
        require(initial["status"] == "ready" and "41" in initial["fragments"][0]["content"], "local")
        pin = initial["pin"]
        require(ask(there, ["read", pin]) == initial, "peer disagreement")
        require(ask(there, ["drop", pin]) == {"lost": True}, "response not dropped")
        require(ask(there, ["read", pin]) == initial, "retry after process loss")
        stale = ask(there, ["edit", pin])
        require(stale.get("reason") == "stale" and "fragments" not in stale, "stale leak")
        require(ask(here, ["read", pin]) == initial, "isolation")
        changed = ask(here, ["edit", None])
        require(changed["pin"] != pin and "42" in changed["fragments"][0]["content"], "revision")
        require(ask(there, ["read", changed["pin"]]) == changed, "catch-up")
        for op in ("deny", "restart"):
            denied = ask(there, [op, changed["pin"]])
            require(denied.get("reason") == "unavailable" and "fragments" not in denied, "revocation")
        print("PASS peer pin, dropped reply, worker loss, retry, divergence, stale refusal, recovery, revocation")
    finally:
        for proc in reversed(peers):
            stop(proc)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--serve", action="store_true")
    parser.add_argument("--peer", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if args.serve:
        serve(binary)
    else:
        local = [sys.executable, "-B", __file__, "--binary", str(binary), "--serve"]
        compare(local, args.peer or local)


if __name__ == "__main__":
    main()
