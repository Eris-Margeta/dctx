# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Check routing before the runner can execute any checkout or setup step."""
from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github/workflows"
MAIN = ("github.repository == 'Eris-Margeta/dctx' && github.ref == 'refs/heads/main' && "
        "(github.event_name == 'push' || github.event_name == 'workflow_dispatch')")
POOL = """fromJSON('["self-hosted","Linux","X64","dctx","dctx-fast"]')"""
REBUILD = " && (!inputs.ref || inputs.ref == github.sha)"
RELEASE = {"release.yml", "release-desktop.yml"}


def route(matrix=False, extra="", fallback=None):
    prefix = "matrix.os == 'ubuntu-24.04' && " if matrix else ""
    other = fallback or ("matrix.os" if matrix else "'ubuntu-24.04'")
    return f"${{{{ ({prefix}{MAIN}{extra}) && {POOL} || {other} }}}}"


class RunnerRouting(unittest.TestCase):
    def test_all_jobs_guard_the_pool(self):
        expected = {
            "ci.yml": [route()],
            "deploy-site.yml": [route()],
            "fuzz-smoke.yml": [route()],
            "go.yml": [route(True)],
            "holy-trinity.yml": [route()],
            "npm.yml": [route(True)],
            "performance.yml": [route()],
            "python-packages.yml": [route(), route(True)],
            "reproducible.yml": [route(extra=REBUILD)] * 3,
            "tests.yml": [route(True, fallback="(matrix.os == 'macos-15' && 'macos-15' || matrix.os == 'macos-15-intel' && 'macos-15-intel' || 'ubuntu-24.04')")],
        }
        paths = sorted(WORKFLOWS.glob("*.y*ml"))
        self.assertEqual({p.name for p in paths}, set(expected) | RELEASE)
        for path in paths:
            with self.subTest(path=path.name):
                text = path.read_text()
                self.assertNotRegex(text.lower(), r"pull_request_target|windows-|win_latency")
                routes = re.findall(r"(?m)^\s*runs-on: (.+)$", text)
                self.assertTrue(routes)
                if path.name in RELEASE:
                    self.assertNotIn("self-hosted", text)
                    self.assertNotIn("dctx-fast", text)
                    continue
                self.assertEqual(routes, expected[path.name])
                self.assertNotIn("contents: write", text)
                self.assertEqual(text.count("uses: actions/checkout@"),
                                 text.count("persist-credentials: false"))
                refs = re.findall(r"(?m)^          ref: (.+)$", text)
                self.assertEqual(refs, ["$" + "{{ inputs.ref }}", "$" + "{{ needs.source.outputs.commit }}"]
                                 if path.name == "reproducible.yml" else [])

    def test_reject_untrusted_setup_before_reading_toolchains(self):
        trusted = dict(GITHUB_REPOSITORY="Eris-Margeta/dctx", GITHUB_REF="refs/heads/main",
                       GITHUB_EVENT_NAME="push", RUNNER_OS="Linux", RUNNER_ARCH="X64")
        for key, value in (("GITHUB_REPOSITORY", "fork/dctx"), ("GITHUB_REF", "refs/heads/feature"),
                           ("GITHUB_REF", "refs/tags/v1.4.0"), ("GITHUB_EVENT_NAME", "pull_request"),
                           ("RUNNER_OS", "macOS"), ("RUNNER_ARCH", "ARM64")):
            with self.subTest(key=key, value=value):
                result = subprocess.run(["bash", "tools/ci/runner-env.sh"], cwd=ROOT,
                                        env={**trusted, key: value}, capture_output=True)
                self.assertEqual(result.returncode, 1)
                self.assertEqual(result.stdout + result.stderr, b"")


if __name__ == "__main__":
    unittest.main()
