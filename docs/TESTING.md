<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Testing

## Holy Trinity Testing

The [formal workflow](../.github/workflows/holy-trinity.yml) runs the pinned
Holy Trinity Testing CLI on pull requests and pushes to main. Run
`just trinity-prepare` and `just trinity` with the
[toolchain and replay prerequisites](formal/dctx-evidence/README.md).
The gate checks TLA+ schedules, Lean 4 rules, Bend 2 predictions, their
negative controls and Rust behavior. Preserve ordinary unit, integration
and end-to-end coverage when adding a model.

## Continuous integration

CI (`.github/workflows/ci.yml`) runs on pushes to `main`, all pull requests
(including forks), and manual dispatch. It is one fail-fast chain, cheapest stage
first:

1. **quality**: one Linux/stable job with the format, lint, docs and release gates
   described below.
2. **linux**, then **macos**: each calls the reusable
   [`tests.yml`](../.github/workflows/tests.yml) workflow for that stage's runners.
3. **packages**: separate workflows that run on every push to `main` and every pull
   request, in parallel with CI, so each has its own badge and commit check:
   [`npm.yml`](../.github/workflows/npm.yml) (Node transport, CLI parity and tarball
   contents on Linux and macOS with Node 18 and 24; packs the client
   without publishing), [`go.yml`](../.github/workflows/go.yml) (generated API,
   race and every-verb CLI parity tests; Go 1.23 and stable on Linux, stable on
   macOS), [`python-packages.yml`](../.github/workflows/python-packages.yml)
   (transport tests on Python 3.11 and 3.13, native platform wheels on their own
   hosts, and an offline install from a local wheelhouse),
   [`performance.yml`](../.github/workflows/performance.yml) (synthetic CLI and
   catalog benchmarks under an instruction counter, checked against the committed
   baseline) and [`fuzz-smoke.yml`](../.github/workflows/fuzz-smoke.yml) (bounded
   parser property targets with a 180-second budget) and
   [`reproducible.yml`](../.github/workflows/reproducible.yml)
   (two clean Linux musl builds must match byte for byte).
4. **Website deploy** is not a CI job. The maintainer's own host pulls the green `main`
   build and publishes the website; CI only builds and checks it.

Inside CI, a stage starts only when every earlier stage passed, and a failing step stops its
job. Inside a stage, the first failing OS/toolchain combination cancels the rest
of the stage (`fail-fast: true`) and every later test stage, so a red commit does not
pay for the later test hosts. Manual dispatch can start at one stage, stop after
another (`start`/`until`) and pass a test-name `filter`, to iterate on one
platform failure without rerunning the whole chain. The package workflows can also be dispatched on their
own. A release is refused unless every workflow, check-run and commit status on the commit is green
(`tools/release/require-green-ci.sh`). The release workflows
(`release.yml` on `v*` tags, which also calls `reproducible.yml`, and
the disabled desktop preview workflow `release-desktop.yml`) are separate from this chain.

Each test-stage combination below runs `cargo test --workspace --locked --exclude
dctx-desktop --exclude dctx-desktop-api`, including doctests. Logs show the
resolved compiler version and native host architecture. Test jobs allow 90
minutes; the Linux quality job allows 60 minutes.

| Matrix label | Requested architecture | Toolchains |
| --- | --- | --- |
| `ubuntu-24.04` | x64 | stable, MSRV |
| `macos-15` | ARM64 | stable, MSRV |
| `macos-15-intel` | x64 | stable, MSRV |

The Linux x64 label selects the self-hosted `dctx-fast` pool for pushes and
manual runs on the upstream `main` branch. This applies to quality, tests,
Holy Trinity Testing, benchmarks, reproducibility checks, website builds
and package jobs. A manual rebuild of a different revision stays on GitHub.
GitHub also hosts pull requests, forks, native macOS and Linux ARM64 jobs
and signed release workflows, including provenance and release rebuilds.

The pool needs a dedicated unprivileged Debian x64 build account, Python 3.13
with venv and development headers, Git, a C/C++ toolchain, musl-tools, pkg-config,
libssl-dev, libjpeg-dev, libfreetype-dev, zlib1g-dev, curl,
unzip, zstd, OpenSSL, strace and Valgrind. Provision Rustup with the
[CI and release pins](../tools/release/toolchain.env), rustfmt and Clippy on
the CI toolchain, the x86_64 Linux musl target on the release toolchain,
the workspace MSRV and the [benchmark compiler](../.github/workflows/performance.yml).
[Job setup](../tools/ci/runner-env.sh) bounds parallelism and prepares a fresh
Python environment per job. Use a private, non-group-writable workspace and
keep the pool isolated from deployment credentials. Run
`python3 -B -m unittest tools.ci.test_runner_routing` after workflow changes.

The workflow reads `workspace.package.rust-version` (or root `package.rust-version`)
from `Cargo.toml`. The workspace declares MSRV **1.91**.
Existing unit tests use [`Duration::from_mins`](https://doc.rust-lang.org/std/time/struct.Duration.html#method.from_mins),
stable since Rust 1.91; a local Rust 1.90.0 run fails to compile those tests.
Desktop packages are excluded.

From a fresh checkout, run `bun install` and `bun run build` in
`apps/dctx-desktop` to prepare the frontend for the full workspace build.
From the repository root, run `cargo test --workspace docs_examples` to verify
relative links in the root README and top-level Markdown files in `docs/`. On Unix it also runs
shell fences marked `sh runnable`. Use the marker for offline examples that
use dctx or shell builtins and only write inside the example project. Each
block gets a fresh temporary project and isolated home and cache. The fixture
provides `Config`, `Session`, `ping` and `alpha_body` in `src/lib.rs`, another
`Config` in `packages/service-a/src/lib.rs`, and the Go lexer fixture used in
the modalities guide.

The Linux quality job checks formatting, Clippy with `-D warnings`,
Rust documentation with `-D warnings`, licence manifests and `THIRD_PARTY.md`, the
existing `deny.toml` licence policy, the website (including release-binary capture
drift), playground tests, and the release gates with `strace`.
The quality job also runs cargo-audit, the release supply-chain script tests,
workflow validation and CLI/RPC golden byte parity. Its steps run in order and
the first failing step stops the job and the chain.
Actions use full commit SHAs. Hosted Rust build caches are separated by OS, toolchain and job. Workflow permissions are `contents: read`; newer PR runs
cancel older runs for the same PR.

Run the same tests locally from the repository root with Rustup and Python 3.11+
(CI tests Python 3.11 through 3.13).

```sh
export PATH="$HOME/.cargo/bin:$PATH"
umask 022
rustup toolchain install stable --profile minimal --component rustfmt --component clippy
rustup toolchain install 1.91.0 --profile minimal
python3 - <<'PY'
import subprocess
results = []
for toolchain in ("stable", "1.91.0"):
    print(f"Testing {toolchain}", flush=True)
    result = subprocess.run(
        ["cargo", f"+{toolchain}", "test", "--workspace", "--locked",
         "--exclude", "dctx-desktop", "--exclude", "dctx-desktop-api"],
        close_fds=True,
    )
    results.append(result.returncode)
raise SystemExit(int(any(results)))
PY
cargo +stable fmt --all -- --check
cargo +stable clippy --workspace --locked --exclude dctx-desktop --exclude dctx-desktop-api --all-targets -- -D warnings
RUSTDOCFLAGS='-D warnings' cargo +stable doc --workspace --locked --exclude dctx-desktop --exclude dctx-desktop-api --no-deps
bash scripts/spdx_check.sh
python3 scripts/third_party.py --out target/THIRD_PARTY.md
diff -u THIRD_PARTY.md target/THIRD_PARTY.md
# Only when deny.toml exists:
cargo +stable install cargo-deny --version 0.20.2 --locked
cargo +stable deny --locked check licenses
cargo +stable build --release --locked -p dctx-cli
python3 -m venv tools/website/.venv
tools/website/.venv/bin/python -m pip install -r tools/website/requirements.txt
DCTX_BIN="$PWD/target/release/dctx-cli" tools/website/.venv/bin/python tools/website/check.py
cargo +stable test --locked --manifest-path tools/playground/Cargo.toml
# Linux, with strace installed:
scripts/release-check.sh --quick "$PWD/target/release/dctx-cli"
```

Use a full git history for website document
date checks. `DCTX_DENY_LIST` enables the separate publish deny-list check when its
external policy file is available; it is not supplied by this workflow.

Every CLI integration test must create CLI child commands through the shared
`crates/dctx-cli/tests/common/mod.rs` helper (`mod common;`).
That helper owns a fresh temporary home/config/cache environment for each test
and prevents inherited user configuration or caches from changing results. Keep
the temporary environment alive until every child has exited. Do not spawn the
CLI directly or mutate the parent process environment. CI closes inherited file
descriptors before launching Cargo as required by native confinement tests; this
does not replace per-test environment isolation. The helper is shared by the CLI integration tests.
