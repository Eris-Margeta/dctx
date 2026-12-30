#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Compare a local dctx and a second binary in a disposable, offline Linux container."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from evidence_performance import Stream, environment, packet

IMAGE = "rust@sha256:bb875b0f8ce726053e259034848c471840e96bfe591fd52556178ae9a05e6126"


def docker(*args, data=None):
    return subprocess.check_output(["docker", *args], input=data, timeout=30, text=True).strip()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def qualify(binary, node, work):
    project = work / "project"
    project.mkdir()
    original = "//! example\npub fn answer() -> u32 { 41 }\n"
    changed = original.replace("41", "42")
    (project / "answer.rs").write_text(original)
    docker("exec", node, "mkdir", "/fixture")
    def write(file, text):
        docker("exec", "-i", node, "tee", "/fixture/" + file, data=text)
    write("answer.rs", original)
    local = [str(binary), "evidence", "--stdio"]
    remote = ["docker", "exec", "-i", "-w", "/fixture", node, "/dctx", "evidence", "--stdio"]
    bind = packet("answer.rs")
    bind["source"]["mode"] = "strict_live"
    with Stream(local, project, environment(work / "local")) as here, \
            Stream(remote, project, None) as there:
        local_frame = here.exchange(bind)
        linux_frame = there.exchange(bind)
        require(local_frame == linux_frame, "independent copies disagree")
        ready = json.loads(local_frame)
        require(ready["status"] == "ready" and "41" in ready["fragments"][0]["content"],
                "missing initial evidence")
        pinned = dict(bind, source=dict(bind["source"], pin=ready["pin"]))
        require(there.exchange(pinned) == local_frame, "foreign pin mismatch")
        write("answer.rs", changed)
        stale = json.loads(there.exchange(pinned))
        require(stale.get("reason") == "stale" and "fragments" not in stale, "stale response")
        require(here.exchange(pinned) == local_frame, "remote change leaked to local input")
        (project / "answer.rs").write_text(changed)
        after = here.exchange(bind)
        require(after != local_frame and after == there.exchange(bind), "divergence after catch-up")
        require("42" in json.loads(after)["fragments"][0]["content"], "wrong updated bytes")
        write(".dctxignore", "answer.rs\n")
        denied = json.loads(there.exchange(bind))
        require(denied.get("reason") == "unavailable" and "fragments" not in denied, "policy leak")
    with Stream(remote, project, None) as restarted:
        denied = json.loads(restarted.exchange(bind))
        require(denied.get("reason") == "unavailable" and "fragments" not in denied, "restart leak")
    print("PASS independent copies, peer pin, stale refusal, isolation, catch-up, exclusion and restart")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--local", type=Path, required=True)
    parser.add_argument("--linux", type=Path, required=True)
    args = parser.parse_args()
    node = docker("run", "--pull=never", "--detach", "--rm", "--cap-drop=ALL",
                  "--security-opt=no-new-privileges", "--network=none", IMAGE, "sleep", "180")
    try:
        docker("cp", str(args.linux.resolve(strict=True)), node + ":/dctx")
        with tempfile.TemporaryDirectory() as work:
            qualify(args.local.resolve(strict=True), node, Path(work))
    finally:
        docker("rm", "-f", node)


if __name__ == "__main__":
    main()
