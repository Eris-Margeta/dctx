#!/usr/bin/env python3
"""Exercise archive checks, npm tarballs and the shim without publishing anything."""
import hashlib
import importlib.util
import io
import json
import os
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("prepare_npm", ROOT / "tools/release/prepare-npm.py")
prepare_npm = importlib.util.module_from_spec(spec)
spec.loader.exec_module(prepare_npm)


HANDSHAKE = (
    b'#!/bin/sh\nif [ "$1" = rpc ]; then\n'
    b'IFS= read -r request\n'
    b"printf '%s\\n' '{\"id\":\"0\",\"engine_version\":\"1.2.3\",\"result\":{\"protocol_version\":\"1.0.0\",\"verbs\":[\"hello\"]}}'\n"
    b'cat >/dev/null\nexit 0\nfi\n'
)


def write_archives(artifacts):
    artifacts.mkdir()
    binary = HANDSHAKE + b'printf "arg=<%s>\\n" "$@"\nexit 23\n'
    rows = []
    for target in prepare_npm.PLATFORMS.values():
        archive = artifacts / f"dctx-{target}.tar.gz"
        with tarfile.open(archive, "w:gz") as package:
            entry = tarfile.TarInfo("dctx")
            entry.size, entry.mode = len(binary), 0o755
            package.addfile(entry, io.BytesIO(binary))
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        rows.append(f"{digest}  {archive.name}")
    # GNU binary marker and uppercase digests are permitted input syntax.
    digest, filename = rows[-1].split("  ")
    rows[-1] = f"{digest.upper()} *{filename}"
    return rows


def run_prepare(artifacts, packages):
    return subprocess.run([sys.executable, "-B", str(ROOT / "tools/release/prepare-npm.py"),
                           "v1.2.3", str(artifacts), "--out-dir", str(packages)],
                          capture_output=True, text=True)


class Packaging(unittest.TestCase):
    def test_artifacts_tarballs_and_shim(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            artifacts, packages = directory / "artifacts", directory / "packages"
            checksums = write_archives(artifacts)
            sbom = artifacts / "release.spdx.json"
            sbom.write_bytes(b"{}")
            checksums.append(f"{hashlib.sha256(sbom.read_bytes()).hexdigest()}  {sbom.name}")
            (artifacts / "SHA256SUMS").write_text("\n".join(checksums) + "\n")
            result = run_prepare(artifacts, packages)
            self.assertEqual(result.returncode, 0, ascii(result.stderr))
            self.assertEqual({p.name for p in packages.iterdir()},
                             {"dctx", *(f"cli-{p}" for p in prepare_npm.PLATFORMS)})
            for package in sorted(packages.iterdir()):
                manifest = json.loads((package / "package.json").read_text())
                self.assertEqual(manifest["version"], "1.2.3")
                expected_name = "@tejl/dctx" if package.name == "dctx" else f"@tejl/dctx-{package.name.removeprefix('cli-')}"
                self.assertEqual(manifest["name"], expected_name)
                self.assertEqual(manifest["publishConfig"], {"access": "public"})
                if package.name == "dctx":
                    self.assertEqual(manifest["bin"], {"dctx": "bin/dctx.js"})
                    self.assertEqual(manifest["optionalDependencies"],
                                     {f"@tejl/dctx-{p}": "1.2.3" for p in prepare_npm.PLATFORMS})
                result = subprocess.run(["npm", "pack", "--dry-run", "--json", "--ignore-scripts"],
                                        cwd=package, capture_output=True, text=True, check=True)
                payload = json.loads(result.stdout)
                if isinstance(payload, dict):
                    # npm 12 keys the report by package name.
                    self.assertEqual(list(payload), [expected_name])
                    metadata = payload[expected_name]
                else:
                    self.assertIsInstance(payload, list)
                    self.assertEqual(len(payload), 1)
                    metadata = payload[0]
                self.assertEqual(metadata["name"], expected_name)
                self.assertEqual(metadata["filename"], f"{expected_name.removeprefix('@').replace('/', '-')}-1.2.3.tgz")
                contents = {f["path"] for f in metadata["files"]}
                self.assertTrue({"LICENSE", "NOTICE", "README.md", "package.json"} <= contents)
                executable = "dctx.js" if package.name == "dctx" else "dctx"
                self.assertIn(f"bin/{executable}", contents)
                self.assertNotIn("scripts", manifest)
                print(f"npm pack --dry-run: {manifest['name']!a} PASS")

            main = packages / "dctx"
            current = subprocess.check_output(
                ["node", "-p", "process.platform + '-' + process.arch"], text=True
            ).strip()
            self.assertIn(current, prepare_npm.PLATFORMS)
            native = packages / f"cli-{current}"
            native_package = f"dctx-{current}"
            modules = main / "node_modules/@tejl"
            modules.mkdir(parents=True)
            (modules / native_package).symlink_to(native, target_is_directory=True)
            command = ["node", str(main / "bin/dctx.js"), "with spaces", "--flag", "λ"]
            env = {**os.environ, "XDG_CACHE_HOME": str(directory / "cache"),
                   "HOME": str(directory / "home")}
            env.pop("DCTX_BIN", None)
            result = subprocess.run(command, capture_output=True, text=True, env=env)
            self.assertEqual(result.returncode, 23)
            self.assertEqual(result.stdout, "arg=<with spaces>\narg=<--flag>\narg=<λ>\n")
            self.assertEqual(result.stderr, "")
            (native / "bin/dctx").write_bytes(HANDSHAKE + b"kill -TERM $$\n")
            result = subprocess.run(command, capture_output=True, text=True, env=env)
            self.assertEqual(result.returncode, -15)
            (modules / native_package).unlink()
            result = subprocess.run(command, capture_output=True, text=True, env=env)
            self.assertEqual(result.returncode, 1)
            self.assertIn(f"npm install @tejl/{native_package}@1.2.3", result.stderr)
            self.assertIn("npm install @tejl/dctx normally includes it as an optional dependency.", result.stderr)

    def test_invalid_inputs_preserve_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            artifacts = Path(tmp) / 'artifacts\n\x1b"'
            packages = Path(tmp) / "packages"
            sentinel = packages / "dctx/package.json"
            sentinel.parent.mkdir(parents=True)
            sentinel.write_bytes(b"keep this manifest")
            rows = write_archives(artifacts)
            digest, filename = rows[-1].split(" *")
            good = rows[-1]
            bad = f"{'0' * 64}  {filename}"
            manifest = artifacts / "SHA256SUMS"

            def assert_rejected(reason):
                result = run_prepare(artifacts, packages)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)
                self.assertEqual(len(result.stderr.splitlines()), 1, ascii(result.stderr))
                self.assertNotIn("\x1b", result.stderr)
                self.assertEqual(result.stdout, "")
                self.assertEqual(sentinel.read_bytes(), b"keep this manifest")
                self.assertEqual(set(packages.rglob("*")), {sentinel.parent, sentinel})

            # The missing manifest diagnostic includes the hostile artifacts path.
            assert_rejected("SHA256SUMS")
            for case, replacements, reason in (
                ("identical duplicate", [good, good], "duplicate SHA256SUMS entry"),
                ("conflict first", [bad, good], "duplicate SHA256SUMS entry"),
                ("conflict last", [good, bad], "duplicate SHA256SUMS entry"),
                ("missing archive row", [], "missing SHA256SUMS entry"),
                ("short digest", [f"{digest[:-1]}  {filename}"], "invalid SHA256SUMS row"),
                ("long digest", [f"{digest}0  {filename}"], "invalid SHA256SUMS row"),
                ("nonhex digest", [f"{'g' * 64}  {filename}"], "invalid SHA256SUMS row"),
            ):
                with self.subTest(case=case):
                    manifest.write_text("\n".join(rows[:-1] + replacements) + "\n")
                    assert_rejected(reason)

            manifest.write_text("\n".join(rows) + "\n")
            (artifacts / filename).write_bytes(b"corrupted")
            assert_rejected("checksum mismatch")

    def test_npm_names_are_scoped_and_pinned(self):
        # The registry refused the unscoped name "dctx" (too similar to existing packages), and
        # publish order depends on these pins. Every package is @tejl/..., at one version.
        npm = ROOT / "packaging/npm"
        wrapper = json.loads((npm / "dctx/package.json").read_text())
        platforms = sorted(npm.glob("cli-*/package.json"))
        self.assertEqual({path.parent.name for path in platforms}, {f'cli-{name}' for name in prepare_npm.PLATFORMS})
        self.assertEqual(wrapper["name"], "@tejl/dctx")
        self.assertEqual(wrapper["bin"], {"dctx": "bin/dctx.js"})
        self.assertEqual(wrapper.get("publishConfig", {}).get("access"), "public")
        pins = wrapper["optionalDependencies"]
        for path in platforms:
            package = json.loads(path.read_text())
            self.assertTrue(package["name"].startswith("@tejl/dctx-"), path)
            self.assertEqual(package["version"], wrapper["version"], path)
            self.assertEqual(pins.get(package["name"]), wrapper["version"], path)
        self.assertEqual(set(pins), {f'@tejl/dctx-{name}' for name in prepare_npm.PLATFORMS})

if __name__ == "__main__":
    unittest.main()
