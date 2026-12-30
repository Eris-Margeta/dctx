#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
# Run from the checkout root. The same recipe is used by release and reproducibility jobs.
set -euo pipefail
umask 022
export PATH="$HOME/.cargo/bin:$PATH"
export RUSTC_WRAPPER=
source tools/release/toolchain.env
target=${1:?usage: build.sh TARGET [OUTPUT_DIRECTORY]}
output=${2:-dist}
case "$target" in
  x86_64-unknown-linux-musl|aarch64-unknown-linux-musl|x86_64-apple-darwin|aarch64-apple-darwin) ;;
  *) printf 'Unsupported release target %q\n' "$target" >&2; exit 2 ;;
esac
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}
export DCTX_GIT_SHA=${DCTX_GIT_SHA:-$(git rev-parse HEAD)}
export CARGO_INCREMENTAL=0
export TZ=UTC LC_ALL=C
source_root=$PWD
cargo_root=${CARGO_HOME:-$HOME/.cargo}
build_root=${CARGO_TARGET_DIR:-$PWD/target}
if [[ "$build_root" != /* ]]; then
  build_root="$PWD/$build_root"
fi
export RUSTFLAGS="--remap-path-prefix=$source_root=/dctx --remap-path-prefix=$cargo_root=/cargo --remap-path-prefix=$build_root=/target -C debuginfo=0"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$source_root=/dctx -fdebug-prefix-map=$source_root=/dctx -ffile-prefix-map=$cargo_root=/cargo -fdebug-prefix-map=$cargo_root=/cargo -ffile-prefix-map=$build_root=/target -fdebug-prefix-map=$build_root=/target"
if [[ "$target" == *-linux-musl ]]; then
  # SQLite still needs native musl C headers/compiler; the final CRT/linker come from Rust.
  cc_variable="CC_${target//-/_}"
  export "$cc_variable=${!cc_variable:-musl-gcc}"
  export RUSTFLAGS="$RUSTFLAGS -C linker=rust-lld -C link-self-contained=yes -C link-arg=--build-id=none"
fi
cargo +"$DCTX_RELEASE_RUST" build --locked --release -p dctx-cli --bin dctx-cli --target "$target"
binary="${CARGO_TARGET_DIR:-target}/$target/release/dctx-cli"
# Compare bytes so extra records (including blank lines) and NULs survive capture.
python3 - "$binary" <<'PYTHON'
import os
import re
import subprocess
import sys
from pathlib import Path

version = Path("VERSION").read_bytes()
match = re.fullmatch(rb"([0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.]+)?)(?:\r?\n)?", version)
if not match:
    sys.exit("Invalid release token in VERSION")
sha = os.environ["DCTX_GIT_SHA"]
if not re.fullmatch(r"[0-9A-Fa-f]{7,}", sha):
    sys.exit("Expected at least seven hexadecimal digits in DCTX_GIT_SHA")
expected = b"dctx " + match[1] + b" (" + sha[:7].encode("ascii") + b")"

try:
    result = subprocess.run([sys.argv[1], "--version"], capture_output=True)
except OSError as error:
    sys.exit(f"Could not execute built CLI: {str(error)!a}")
if result.stderr:
    print(f"Built CLI --version stderr: {result.stderr!r}", file=sys.stderr)
if result.returncode or result.stdout not in (expected + b"\n", expected + b"\r\n"):
    sys.exit(f"Built CLI --version exited {result.returncode}; expected {expected!r}, got {result.stdout!r}")
sys.stdout.buffer.write(result.stdout)
PYTHON
python3 tools/release/supply-chain.py archive --target "$target" --binary "$binary" \
  --out "$output" --epoch "$SOURCE_DATE_EPOCH"
