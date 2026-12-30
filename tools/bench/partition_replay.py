#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Blackhole one strict-live fixture link in both directions. POSIX, loopback only.

Without --peer or --peer-port the second worker runs on this machine. For a
second host, pass a trusted SSH command via --peer or forward a loopback socket
to a fixture started with --serve-port. The relay filters application frames
on its own TCP link. The underlying OS network and SSH session stay up.
"""
import argparse
from contextlib import ExitStack, contextmanager
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import select
import socket
import subprocess
import sys
import tempfile
import time

from peer_replay import EDIT, ORIGINAL, packet

LOOPBACK = "127.0.0.1"
FRAME_LIMIT = 8192
IO_TIMEOUT = 10
IDLE_TIMEOUT = 150
MAX_PARTITION = 120
FIXTURE = "strict-live-partition-v1"


class ReplayError(Exception):
    """Fixed diagnostic suitable for a public replay summary."""


def require(condition, label):
    if not condition:
        raise ReplayError(label)


class Frames:
    """Bounded newline framing over POSIX pipes or a loopback socket."""

    def __init__(self, reader, writer):
        self.reader = reader
        self.writer = writer
        self.pending = bytearray()
        os.set_blocking(reader, False)
        os.set_blocking(writer, False)

    def recv(self, timeout=IO_TIMEOUT):
        deadline = time.monotonic() + timeout
        while True:
            end = self.pending.find(b"\n")
            if end != -1:
                require(end < FRAME_LIMIT, "frame exceeded ceiling")
                line = bytes(self.pending[:end + 1])
                del self.pending[:end + 1]
                return line
            require(len(self.pending) < FRAME_LIMIT, "frame exceeded ceiling")
            remaining = max(0, deadline - time.monotonic())
            if not select.select([self.reader], [], [], remaining)[0]:
                raise ReplayError("frame read deadline")
            try:
                chunk = os.read(self.reader, FRAME_LIMIT - len(self.pending))
            except BlockingIOError:
                continue
            if not chunk:
                require(not self.pending, "truncated frame")
                return None
            self.pending.extend(chunk)

    def send(self, line):
        require(0 < len(line) <= FRAME_LIMIT and line.endswith(b"\n"), "invalid outbound frame")
        deadline = time.monotonic() + IO_TIMEOUT
        remaining = memoryview(line)
        while remaining:
            if not select.select([], [self.writer], [], max(0, deadline - time.monotonic()))[1]:
                raise ReplayError("frame write deadline")
            try:
                count = os.write(self.writer, remaining)
            except BlockingIOError:
                continue
            require(count > 0, "frame write stopped")
            remaining = remaining[count:]

    def quiet(self, timeout):
        return not self.pending and not select.select([self.reader], [], [], timeout)[0]


def encode(value):
    return json.dumps(value, separators=(",", ":"), sort_keys=True).encode() + b"\n"


def decode(line):
    require(line is not None, "peer closed before response")
    try:
        return json.loads(line)
    except (ValueError, RecursionError):
        raise ReplayError("invalid JSON frame") from None


def ask(endpoint, request):
    endpoint.send(encode(request))
    return decode(endpoint.recv())


def socket_frames(sock):
    return Frames(sock.fileno(), sock.fileno())


def listener(port=0):
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        server.bind((LOOPBACK, port))
        server.listen(1)
        server.settimeout(IO_TIMEOUT)
        return server
    except BaseException:
        server.close()
        raise


@contextmanager
def process(command, *, cwd=None, env=None):
    child = subprocess.Popen(
        command, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL, bufsize=0,
    )
    finished = False
    try:
        yield Frames(child.stdout.fileno(), child.stdin.fileno())
        finished = True
    finally:
        child.stdin.close()
        try:
            child.wait(timeout=2)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=2)
            require(not finished, "worker did not exit after EOF")
        finally:
            child.stdout.close()
        if finished:
            require(child.returncode == 0, "worker exited unsuccessfully")


def start_engine(binary, root, env, stack):
    engine = stack.enter_context(process([binary, "evidence", "--stdio"], cwd=root, env=env))
    ready = ask(engine, dict(v=1, op="hello", id="h"))
    require(isinstance(ready, dict) and ready.get("status") == "ready"
            and ready.get("id") == "h", "engine handshake")
    return engine


def serve(endpoint, binary):
    # The peer only selects fixed actions in a new synthetic project.
    # No received filesystem path, executable, or source content is used.
    with binary.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()
    with tempfile.TemporaryDirectory(prefix="dctx-partition-") as work:
        root = Path(work) / "fixture"
        source = root / "src/lib.rs"
        source.parent.mkdir(parents=True)
        source.write_text(ORIGINAL, encoding="utf-8")
        env = dict(HOME=work, XDG_CONFIG_HOME=work, DCTX_CACHE_DIR=work + "/cache",
                   DCTX_AUTO_CLEAN="0", NO_COLOR="1", TMPDIR=work, LC_ALL="C")
        with ExitStack() as engine_stack:
            engine = start_engine(binary, root, env, engine_stack)
            for _ in range(24):
                line = endpoint.recv(IDLE_TIMEOUT)
                if line is None:
                    return
                command = decode(line)
                require(isinstance(command, list) and len(command) == 2, "invalid fixture action")
                op, pin = command
                require(op in ("hello", "read", "edit", "deny", "restart"), "invalid fixture action")
                require(pin is None or (isinstance(pin, str) and len(pin) <= 256),
                        "invalid fixture pin")
                if op == "hello":
                    endpoint.send(encode(dict(fixture=FIXTURE, os=platform.system(),
                                              arch=platform.machine(), binary_sha256=digest)))
                    continue
                if op == "edit":
                    source.write_text(EDIT, encoding="utf-8")
                if op == "deny":
                    (root / ".dctxignore").write_text("src/lib.rs\n", encoding="utf-8")
                if op == "restart":
                    engine_stack.close()
                    engine = start_engine(binary, root, env, engine_stack)
                reply = ask(engine, packet(pin))
                endpoint.send(encode(reply))
            raise ReplayError("fixture request ceiling")


class DuplexRelay:
    """A controlled TCP hop in front of one upstream fixture connection."""

    def __init__(self, client, relay, upstream):
        self.client = client
        self.relay = relay
        self.upstream = upstream
        self.cut_at = None
        self.blocked_requests = 0
        self.blocked_replies = 0

    def send(self, request):
        self.client.send(encode(request))
        line = self.relay.recv()
        require(line is not None, "caller closed before request")
        if self.cut_at is None:
            self.upstream.send(line)
        else:
            self.blocked_requests += 1

    def relay_reply(self):
        line = self.upstream.recv()
        require(line is not None, "peer closed before response")
        if self.cut_at is None:
            self.relay.send(line)
        else:
            self.blocked_replies += 1
        # The fault injector can inspect what it dropped. Only an uncut
        # relay actually writes the frame to the caller's socket.
        return line

    def recv(self):
        require(self.cut_at is None, "unexpected caller read during cut")
        self.relay_reply()
        return self.client.recv()

    def ask(self, request):
        self.send(request)
        return decode(self.recv())

    def cut(self):
        require(self.cut_at is None, "link already cut")
        self.cut_at = time.monotonic()

    def restore(self, seconds):
        remaining = seconds - (time.monotonic() - self.cut_at)
        if remaining > 0:
            time.sleep(remaining)
        require(self.client.quiet(0), "reply reached caller during cut")
        actual_ms = round((time.monotonic() - self.cut_at) * 1000)
        self.cut_at = None
        return actual_ms


@contextmanager
def tcp_relay(upstream):
    with listener() as server, socket.create_connection(server.getsockname(), IO_TIMEOUT) as caller:
        relay, _ = server.accept()
        with relay:
            yield DuplexRelay(socket_frames(caller), socket_frames(relay), upstream)


def identity(reply):
    require(isinstance(reply, dict) and reply.get("fixture") == FIXTURE, "fixture handshake")
    os_name, arch, digest = (reply.get(key) for key in ("os", "arch", "binary_sha256"))
    require(os_name in ("Darwin", "Linux"), "unsupported peer OS")
    require(isinstance(arch, str) and re.fullmatch(r"[a-zA-Z0-9_-]{1,24}", arch), "invalid peer arch")
    require(isinstance(digest, str) and re.fullmatch(r"[0-9a-f]{64}", digest), "invalid binary digest")
    return dict(os=os_name, arch=arch, binary_sha256=digest)


def pin_from(reply, source):
    require(isinstance(reply, dict) and reply.get("v") == 1 and reply.get("id") == "q1"
            and reply.get("status") == "ready" and reply.get("guarantee") == "strict_live",
            "strict-live ready proof")
    fragments = reply.get("fragments", [])
    require(isinstance(fragments, list) and len(fragments) == 1
            and isinstance(fragments[0], dict)
            and fragments[0].get("content") == "src/lib.rs:1-1\n" + source.rstrip("\n"),
            "unexpected fixture evidence")
    pin = reply.get("pin")
    require(isinstance(pin, str) and pin, "missing proof pin")
    return pin


def refusal(reply, reason):
    status = {"stale": "error", "unavailable": "blocked"}[reason]
    require(reply == dict(v=1, id="q1", status=status, reason=reason),
            "wrong or disclosing refusal")


def replay(local, peer, seconds, peer_digest):
    here = identity(ask(local, ["hello", None]))
    there = identity(peer.ask(["hello", None]))
    require(peer_digest is None or there["binary_sha256"] == peer_digest, "peer digest mismatch")
    initial = ask(local, ["read", None])
    pin = pin_from(initial, ORIGINAL)
    require(peer.ask(["read", pin]) == initial, "initial peer parity")

    peer.send(["read", pin])
    peer.cut()
    # Read a real completed upstream reply only after closing the relay gate.
    require(decode(peer.relay_reply()) == initial, "lost reply did not complete upstream")
    # Forwarding this mutation would deny the recovery read below.
    peer.send(["deny", pin])
    require(peer.client.quiet(0.05), "reply reached caller during cut")

    require(ask(local, ["read", pin]) == initial, "local read during cut")
    changed = ask(local, ["edit", None])
    new_pin = pin_from(changed, EDIT)
    require(new_pin != pin, "edit kept old pin")
    refusal(ask(local, ["read", pin]), "stale")

    actual_ms = peer.restore(seconds)
    require(peer.ask(["read", pin]) == initial, "same-pin retry failed")
    refusal(peer.ask(["read", new_pin]), "stale")
    require(peer.ask(["edit", None]) == changed, "explicit peer catch-up failed")
    require(peer.ask(["read", new_pin]) == changed, "caught-up peer pin disagreement")
    refusal(peer.ask(["deny", new_pin]), "unavailable")
    refusal(peer.ask(["restart", new_pin]), "unavailable")
    refusal(peer.ask(["read", None]), "unavailable")
    require(ask(local, ["read", new_pin]) == changed, "peer denial affected local fixture")
    require(peer.blocked_requests == peer.blocked_replies == 1, "wrong partition traffic counts")
    return dict(
        local=here, peer=there, requested_cut_ms=round(seconds * 1000), measured_cut_ms=actual_ms,
        blocked_request_frames=peer.blocked_requests, blocked_reply_frames=peer.blocked_replies,
        checks=["initial_pin_parity", "completed_reply_lost", "request_mutation_blocked",
                "local_autonomy", "same_pin_retry", "stale_divergence", "explicit_catch_up",
                "policy_refusal", "policy_refusal_after_restart", "fixture_isolation"],
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--partition-seconds", type=float, default=1)
    parser.add_argument("--peer-sha256", help="expected peer executable digest")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--serve-stdio", action="store_true", help="run one fixture over stdio")
    mode.add_argument("--serve-port", type=int, help="run one fixture on 127.0.0.1 (0 for auto)")
    mode.add_argument("--peer-port", type=int, help="connect to a fixture at 127.0.0.1:PORT")
    mode.add_argument("--peer", nargs=argparse.REMAINDER, help="trusted stdio peer command, last option")
    args = parser.parse_args()
    require(args.binary is not None, "local binary required")
    require(math.isfinite(args.partition_seconds) and 0.05 <= args.partition_seconds <= MAX_PARTITION,
            "partition duration must be from 0.05 to 120 seconds")
    require(args.peer_sha256 is None or re.fullmatch(r"[0-9a-f]{64}", args.peer_sha256),
            "invalid expected peer digest")
    require(args.serve_port is None or 0 <= args.serve_port <= 65535, "invalid listen port")
    require(args.peer_port is None or 1 <= args.peer_port <= 65535, "invalid peer port")
    require(args.peer is None or args.peer, "missing trusted peer command")
    binary = args.binary.resolve(strict=True)

    if args.serve_stdio:
        serve(Frames(sys.stdin.fileno(), sys.stdout.fileno()), binary)
        return
    if args.serve_port is not None:
        with listener(args.serve_port) as server:
            print(json.dumps({"listen_port": server.getsockname()[1]}), flush=True)
            conn, _ = server.accept()
            with conn:
                serve(socket_frames(conn), binary)
        return

    local_cmd = [sys.executable, "-B", str(Path(__file__).resolve()), "--binary", str(binary),
                 "--serve-stdio"]
    with ExitStack() as stack:
        local = stack.enter_context(process(local_cmd))
        if args.peer_port is not None:
            conn = stack.enter_context(socket.create_connection((LOOPBACK, args.peer_port),
                                                                 IO_TIMEOUT))
            upstream, transport = socket_frames(conn), "loopback_peer_socket"
        else:
            upstream = stack.enter_context(process(args.peer or local_cmd))
            transport = "operator_stdio_peer" if args.peer else "local_stdio_peer"
        relay = stack.enter_context(tcp_relay(upstream))
        result = replay(local, relay, args.partition_seconds, args.peer_sha256)
    print(json.dumps(dict(schema=1, fixture=FIXTURE, status="pass", transport=transport,
                          fault="duplex_frame_blackhole_over_tcp", **result), sort_keys=True))


if __name__ == "__main__":
    try:
        main()
    except (ReplayError, OSError, subprocess.SubprocessError, KeyboardInterrupt) as error:
        if isinstance(error, ReplayError):
            reason = str(error)
        else:
            reason = type(error).__name__
        print(json.dumps(dict(schema=1, fixture=FIXTURE, status="fail", reason=reason),
                         sort_keys=True))
        sys.exit(1)
