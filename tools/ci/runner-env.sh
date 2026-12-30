#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
# Job-local setup on the dedicated Debian x64 build pool. No root or mutable
# toolchain defaults. Only run this step after a trusted checkout.
set -euo pipefail
umask 022
[[ $GITHUB_REPOSITORY == Eris-Margeta/dctx && $GITHUB_REF == refs/heads/main &&
   ( $GITHUB_EVENT_NAME == push || $GITHUB_EVENT_NAME == workflow_dispatch ) &&
   $RUNNER_OS == Linux && $RUNNER_ARCH == X64 ]] || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
source tools/release/toolchain.env
rustc "+$DCTX_CI_RUST" --version
echo "$HOME/.cargo/bin" >> "$GITHUB_PATH"
{
    echo "RUSTUP_TOOLCHAIN=${RUSTUP_TOOLCHAIN:-$DCTX_CI_RUST}"
    echo 'RUSTC_WRAPPER='
    echo 'CARGO_BUILD_JOBS=4'
    echo 'CARGO_INCREMENTAL=0'
    echo 'CARGO_PROFILE_DEV_DEBUG=0'
    echo 'CARGO_PROFILE_TEST_DEBUG=0'
    echo 'RUST_TEST_THREADS=3'
    echo 'GOMAXPROCS=4'
} >> "$GITHUB_ENV"

# setup-python has no Debian image in the runner tool cache. Use the system
# interpreter in a fresh venv, or a pinned installer for a different matrix pin.
requested=${1:-system}
py="$RUNNER_TEMP/job-python"
case "$requested" in
    system|3.13)
        python3 -m venv "$py"
        ;;
    3.11|3.12.8)
        boot="$RUNNER_TEMP/python-bootstrap"
        python3 -m venv "$boot"
        printf '%s\n' 'uv==0.14.0 --hash=sha256:db600d1278ae358b79cad74f956e1e147a9d234303dbf67c2749bb9f0446bb66' > "$boot/uv.txt"
        "$boot/bin/python" -m pip install --only-binary=:all: --no-deps --require-hashes -r "$boot/uv.txt"
        "$boot/bin/uv" venv --no-config --managed-python --python "$requested" --seed "$py"
        ;;
    *) echo "Unsupported Python pin" >&2; exit 1 ;;
esac
"$py/bin/python" - "$requested" <<'PY'
import sys
pin = sys.argv[1]
print(sys.version)
if pin != 'system':
    expected = tuple(map(int, pin.split('.')))
    if sys.version_info[:len(expected)] != expected:
        raise SystemExit('Wrong Python version for the requested job')
PY
echo "$py/bin" >> "$GITHUB_PATH"
