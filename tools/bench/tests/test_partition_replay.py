# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Check bounded frames, duplex isolation and the strict-live replay entry point."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import unittest

BENCH = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(BENCH))
import partition_replay as replay


class Transport(unittest.TestCase):
    def test_partial_frame_times_out_and_truncation_is_detected(self):
        sender, reader = socket.socketpair()
        with sender, reader:
            receiver = replay.socket_frames(reader)
            sender.sendall(b'{"partial":')
            with self.assertRaisesRegex(replay.ReplayError, "frame read deadline"):
                receiver.recv(0.02)
            sender.shutdown(socket.SHUT_WR)
            with self.assertRaisesRegex(replay.ReplayError, "truncated frame"):
                receiver.recv(0.02)

    def test_frame_limit(self):
        pair_left, pair_right = socket.socketpair()
        with pair_left, pair_right:
            receiver = replay.socket_frames(pair_right)
            pair_left.sendall(b"x" * replay.FRAME_LIMIT)
            with self.assertRaisesRegex(replay.ReplayError, "frame exceeded ceiling"):
                receiver.recv(0.1)

    def test_cut_discards_both_directions_on_only_its_tcp_link(self):
        left, right = socket.socketpair()
        other_left, other_right = socket.socketpair()
        with left, right, other_left, other_right, replay.tcp_relay(replay.socket_frames(left)) as hop:
            peer = replay.socket_frames(right)
            unaffected = replay.socket_frames(other_left)
            hop.send(["first"])
            self.assertEqual(replay.decode(peer.recv(0.1)), ["first"])
            hop.cut()
            hop.send(["blocked"])
            peer.send(replay.encode(["lost"]))
            self.assertEqual(replay.decode(hop.relay_reply()), ["lost"])
            self.assertTrue(hop.client.quiet(0.02))
            self.assertTrue(peer.quiet(0.02))

            other_right.sendall(b'"still live"\n')
            self.assertEqual(replay.decode(unaffected.recv(0.1)), "still live")
            hop.restore(0.05)
            hop.send(["next"])
            self.assertEqual(replay.decode(peer.recv(0.1)), ["next"])
            peer.send(replay.encode(["new"]))
            self.assertEqual(replay.decode(hop.recv()), ["new"])
            self.assertEqual((hop.blocked_requests, hop.blocked_replies), (1, 1))


@unittest.skipUnless(os.environ.get("DCTX_PARTITION_BINARY"), "set DCTX_PARTITION_BINARY")
class StrictLiveCLI(unittest.TestCase):
    def setUp(self):
        self.binary = str(Path(os.environ["DCTX_PARTITION_BINARY"]).resolve(strict=True))
        self.base = [sys.executable, "-B", str(BENCH / "partition_replay.py"), "--binary", self.binary]

    def run_replay(self, *args, good=True):
        result = subprocess.run(
            [*self.base, "--partition-seconds", "0.08", *args],
            capture_output=True, check=False, timeout=30, text=True,
        )
        self.assertEqual(result.returncode, 0 if good else 1, result.stdout)
        self.assertEqual(result.stderr, "")
        summary = json.loads(result.stdout)
        self.assertEqual(summary["fixture"], "strict-live-partition-v1")
        self.assertNotIn(self.binary, result.stdout)
        return summary

    def assert_recovery(self, summary, transport):
        self.assertEqual(summary["status"], "pass")
        self.assertEqual(summary["transport"], transport)
        self.assertGreaterEqual(summary["measured_cut_ms"], summary["requested_cut_ms"])
        self.assertEqual(summary["requested_cut_ms"], 80)
        self.assertEqual(summary["blocked_request_frames"], 1)
        self.assertEqual(summary["blocked_reply_frames"], 1)
        self.assertEqual(summary["local"], summary["peer"])
        self.assertTrue({"same_pin_retry", "local_autonomy", "stale_divergence",
                         "policy_refusal_after_restart"}.issubset(summary["checks"]))

    def test_local_workers(self):
        self.assert_recovery(self.run_replay(), "local_stdio_peer")

    def test_trusted_stdio_command(self):
        self.assert_recovery(
            self.run_replay("--peer", *self.base, "--serve-stdio"), "operator_stdio_peer",
        )

    def test_loopback_socket_worker(self):
        with replay.process([*self.base, "--serve-port", "0"]) as server:
            port = replay.decode(server.recv())["listen_port"]
            self.assert_recovery(self.run_replay("--peer-port", str(port)), "loopback_peer_socket")

    def test_digest_mismatch_has_public_failure(self):
        summary = self.run_replay("--peer-sha256", "0" * 64, good=False)
        self.assertEqual(summary["status"], "fail")
        self.assertEqual(summary["reason"], "peer digest mismatch")


if __name__ == "__main__":
    unittest.main()
