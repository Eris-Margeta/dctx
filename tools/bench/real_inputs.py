#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Materialize the public real-project fixtures from Git and a local crates.io cache."""
import argparse
from io import BytesIO
from pathlib import Path
import subprocess
import tarfile

from real_projects import OLD, TASKS, digest, expected, tree_digest


ARCHIVES = {
    "memchr-2.8.3": "cf8baf1c55e62ffcace7a9f06f4bd9cd3f0c4beb022d3b367256b91b87513d98",
    "regex-1.13.1": "f020237b6c8eed93db2e2cb53c00c60a8e1bc73da7d073199a1180401450218d",
    "serde_json-1.0.149": "83fc039473c5595ace860d8c4fafa220ff474b3fc6bfdb4293327f1a37e94d86",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--crate-cache", type=Path, required=True, help="directory with the three .crate files")
    parser.add_argument("--output", type=Path, required=True, help="new directory")
    args = parser.parse_args()
    for name, sha in ARCHIVES.items():
        if digest(args.crate_cache / (name + ".crate")) != sha:
            parser.error(f"unexpected archive digest for {name}")
    tree = subprocess.check_output(["git", "archive", OLD + ":crates/dctx"],
                                   cwd=Path(__file__).resolve().parents[2])
    args.output.mkdir(parents=True, exist_ok=False)
    with tarfile.open(fileobj=BytesIO(tree)) as archive:
        archive.extractall(args.output / "dctx", filter="data")
    for name in ARCHIVES:
        with tarfile.open(args.crate_cache / (name + ".crate")) as archive:
            archive.extractall(args.output, filter="data")
    for name, path, symbol in TASKS:
        expected((args.output / name / path).read_bytes(), symbol)
    for name in sorted({task[0] for task in TASKS}):
        print(name, tree_digest(args.output / name))


if __name__ == "__main__":
    main()
