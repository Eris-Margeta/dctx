<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta -->
# What dctx is

dctx is the Deterministic Evidence and Context Engine. It reads local project
files and returns material you can check. A [source build](https://www.dctx.internet.technology/docs/evidence/) can
verify exact byte ranges, Rust declarations and direct containment with
citations. Use the released pack and map commands for exploration.

The goal is the smallest context that answers a specific question. Ranked
selection can miss relevant material. The shipped engine selects lexical symbols and document
sections, verifies source reads and bounds answers. A 200 GB folder needs a
relevant sub-root and ignore rules; output budgets do not bound scanning.
Byte stability enables reuse, while provider cache rules determine actual hits.
dctx has no embeddings, network, telemetry or agent loop in its pack/map
workflows. It does not call a model or execute the task for you.

> dctx is an advanced tool with several ways to use it. Used well, it cuts irrelevant text from selected tool answers. It does not save tokens by default; savings depend on a system reusing byte-identical, prefix-stable context. Extra calls can add tokens. If you are new, follow the safe path: one project, the system binary, direct CLI commands. Measure before you change anything.

## Choose your path

Choose one of these four paths. Each starts with a shipped workflow; the planned
scope and distribution features are labeled explicitly.

1. [One giant folder](#one-giant-folder)
2. [Many small projects](#many-small-projects)
3. [Agent builder embedding a library](#agent-builder-embedding-a-library)
4. [Team / enterprise admin](#team--enterprise-admin)

### One giant folder

One giant folder (e.g. 200 GB): system binary; per-root ignore policy; name a sub-root/--place in tasks. Pitfall: pointing agents at the whole root.

Install the [system binary](#safe-path-in-ten-minutes), choose a relevant package,
and put exclusions in that root's `.dctxignore` before the first query:

```sh runnable
dctx map find Config --place packages/service-a --budget 500 --limit 5
```

Expect bounded symbol IDs and line ranges, not a complete answer about the whole
parent tree. Use an ID with `map read`. There is no general receipt yet;
`--json` exposes freshness, precision and pagination. Each invocation checks
source stamps; no daemon or file watcher is used. Catalog-first sharding and a
unified policy file are planned. Read the
[huge-tree limits and ignore example](https://www.dctx.internet.technology/docs/modalities/#huge-trees-scope-before-indexing)
before warming an index; `--in` only filters after indexing.

### Many small projects

Many small projects: system binary; CLI commands from each project root; no project dependency. Pitfall: stale caches of deleted projects -> cache gc/purge.

Install one binary on PATH and use it from a shell or your agent's shell tool.
Run commands from the intended project root. No project dependency is required.
Start with `dctx map find`, then `dctx map read` using its exact ID. Expect source plus
freshness and precision in JSON, not a general receipt or session delta.

```sh runnable
dctx cache status
dctx cache gc --dry-run
```

To target a deleted project, copy the cached root path or root ID from
`cache status` and pass it to `dctx cache purge --root ROOT --dry-run`.
Inspect the preview before replacing `--dry-run` with `--yes`.
See [cache controls](https://www.dctx.internet.technology/docs/map-mode/#index-cache-and-privacy). Since 1.3,
indexes live in an engine `major.minor` subdirectory (for example `1.3`) of the
cache parent, which is `DCTX_CACHE_DIR` or the platform default `v2` cache root.
When upgrading from pre-1.3, the engine builds a fresh index on first use and
leaves the old unscoped files untouched. Patch releases in the same family
share an index. See [cache isolation](https://github.com/Eris-Margeta/dctx/blob/main/docs/SCOPES.md#cache-isolation) for purge scope.

### Agent builder embedding a library

Agent builder embedding a library: project library with its own pinned binary (Python, Node or Go wrapper over `dctx rpc`); never parse or slice pack text. Pitfall: re-implementing engine logic.

CI builds and tests the wrappers over `dctx rpc`.

- For [Go](https://github.com/Eris-Margeta/dctx/blob/main/packages/go/README.md), use a checkout with a local `go.mod` replacement
  for `packages/go` and set `DCTX_BIN` to a matching release executable.
- For [Python](https://github.com/Eris-Margeta/dctx/blob/main/packages/python/README.md), install the wrapper and matching
  platform wheels from CI wheel artifacts.
- For [Node](https://github.com/Eris-Margeta/dctx/blob/main/packaging/npm/dctx/README.md), run `npm install @tejl/dctx`. The shim
  declares five pinned optional native packages, and npm selects the matching one.

Alternatively, pin the [Rust facade](https://www.dctx.internet.technology/docs/modalities/#rust-library-embed-the-facade) from tagged Git
or invoke the installed CLI as a subprocess. The first runnable Rust example is
in the [library doctest](https://github.com/Eris-Margeta/dctx/blob/main/examples/library/README.md). For subprocess use:

```sh runnable
dctx map find Config --json --budget 500 --limit 5
```

Expect JSON records with IDs and precision/freshness metadata; pass a returned
ID to `map read --json` for `source_utf8`. Keep engine selection and rendering in
the engine. Pass opaque continuation cursors back unchanged rather than slicing
pack text. [Named context](https://www.dctx.internet.technology/docs/context/) adds stable chunk IDs and opt-in delivery
sessions: use `dctx context TARGET --session ID --dedupe`. Delivery history lasts
for the CLI invocation or RPC connection; general receipts remain planned.
A Rust facade `Session` is an in-process API object. See the [scope contract](#two-scopes-one-binary).

### Team / enterprise admin

Team / enterprise admin: system binary via package manager, signature + SBOM verification, one pinned version fleet-wide. Pitfall: mixing project and system versions without checking (`dctx doctor`).

Pin a release archive and verify it against its signed `SHA256SUMS` entry.
Native release archives ship with signatures, SBOMs and provenance. Follow
[download verification](https://github.com/Eris-Margeta/dctx/blob/main/docs/VERIFYING.md), then deploy the verified archive and root
ignore rules through your fleet tooling. Record the resolved binary path and
start with:

```sh runnable
dctx --version --verbose
```

Expect version and feature/precision limits. `dctx doctor` lists the dctx
binaries visible from a directory with their scopes and SHA-256 checksums;
signature-status output is planned. Check paths and versions explicitly during onboarding;
use [release procedure](https://www.dctx.internet.technology/docs/releasing/), [testing](https://github.com/Eris-Margeta/dctx/blob/main/docs/TESTING.md) and
[security reporting](https://www.dctx.internet.technology/security/) for the current controls. Signed
organization policy bundles and audit journals are planned.

#### Air-gap install

Choose the release tag and target triple from your deployment plan before
transfer. Take the selected `dctx-TARGET-airgap.tar.gz` and its
`.sigstore.json` sidecar, **plus the release-level `SHA256SUMS` and
`SHA256SUMS.sigstore.json`**. Windows x64 also uses an outer tarball.
Provision Python 3.11 or later, the [standalone verifier](https://github.com/Eris-Margeta/dctx/blob/main/tools/release/verify-airgap-target.py)
from a trusted checkout, cosign 3.1.4 on PATH, and an independently
authenticated Sigstore root. Keep the transferred files in a private directory
where they stay unchanged through extraction. See the
[trust-root transfer instructions](https://github.com/Eris-Margeta/dctx/blob/main/docs/VERIFYING.md#air-gap-transfer-and-offline-install).

On the disconnected host, start in that directory. Set these inputs to your
own choices and trusted local paths (Linux x64 example).

```sh
TAG=v1.3.2
TARGET=x86_64-unknown-linux-musl
TRUSTED_ROOT="$PWD/trusted_root.json"
VERIFIER="../trusted-tools/verify-airgap-target.py"
```

Run this block in the same shell. It authenticates both the release manifest
and the outer tarball under the selected tag's release workflow and GitHub
Actions issuer. Extraction requires a single manifest row for the full
selected basename and a matching SHA-256 of the compressed bytes.

```sh
set -eu
ASSET="dctx-${TARGET}-airgap.tar.gz"
python3 "$VERIFIER" --target "$TARGET" --tag "$TAG" --trusted-root "$TRUSTED_ROOT"
mkdir verified-dctx
tar -xzf "$ASSET" -C verified-dctx
```

Keep the same tag, trust root and workflow identity for the remaining checks.
Verify [build provenance](https://github.com/Eris-Margeta/dctx/blob/main/docs/VERIFYING.md#verify-github-build-provenance) for the
outer and native archives, carrying `airgap-provenance.jsonl` for the outer
archive and using the enclosed `archive-provenance.jsonl` for the native one.
In `verified-dctx`, authenticate the **inner** `SHA256SUMS` with its own
sidecar and check its hashes before installing `dctx` or `dctx.exe`. Follow
the [platform-specific offline install steps](https://github.com/Eris-Margeta/dctx/blob/main/docs/VERIFYING.md#air-gap-transfer-and-offline-install).

The Linux and Windows x64 fixtures test the checksum decision and record the
cosign arguments. Signature evidence for a release comes from successful
cosign verification of the actual blobs and bundles with your trusted root.

## Safe path in ten minutes

### 1. Install the system binary

Download the archive for your OS and architecture and `SHA256SUMS` from
[GitHub Releases](https://github.com/Eris-Margeta/dctx/releases/tag/v1.3.2).
Compare the archive's SHA-256 with its matching entry before extracting it.
On Linux use `sha256sum ARCHIVE`, on macOS `shasum -a 256 ARCHIVE`, or on Windows
PowerShell `Get-FileHash ARCHIVE -Algorithm SHA256`, replacing `ARCHIVE` with the
downloaded filename. This checks integrity against the release checksums.
Use the [verification guide](https://github.com/Eris-Margeta/dctx/blob/main/docs/VERIFYING.md) to authenticate the archive and checksum manifest.

Extract the archive and put `dctx` (`dctx.exe` on Windows) on your user `PATH`.
Archives cover Linux x64/ARM64, macOS x64/ARM64 and Windows x64.

```sh runnable
dctx --version
```

Use the system binary for interactive agents. This path needs only the CLI.
See [wrapper setup](#agent-builder-embedding-a-library) for application code.

### 2. Choose one project and inspect one answer

Use a small project or a relevant sub-root. Check `.gitignore` and `.dctxignore`
before scanning; leave `DCTX_INDEX_IGNORED` unset. From that directory:

```sh runnable
dctx map find Config --json --budget 500 --limit 5
```

Replace `Config` with a symbol or heading in your project. Read a returned ID
with `dctx map read 'ID' --json`. The JSON includes verified source bytes as
`source_utf8` and reports precision, freshness and pagination. Keep the same
root between calls, because root-relative IDs change when the root changes.

### 3. Use the CLI from your shell or agent

Run from the selected project root. This example assumes `Config` is declared in
`src/lib.rs`. Use the exact ID that `find` returns for your project.

```sh runnable
dctx map find Config --limit 5 --budget 500
dctx map read 's:src/lib.rs#Config' --budget 2000
```

Use the same commands through an agent's shell tool. See the
[map guide](https://www.dctx.internet.technology/docs/map-mode/) for bounds and pagination, and
[agent guidance](https://www.dctx.internet.technology/docs/agents/) for shell usage.

### 4. Measure before changing anything

Run the same small task with grep plus narrow file reads and with dctx CLI.
Record task correctness, number of tool calls, startup instructions and schemas,
all model input/output tokens, provider cache hits, latency and billed cost when
available. Include the history carried into each model turn. Smaller tool
answers alone do not establish whole-session savings.

General receipts are planned. Today, retain JSON metadata and the agent's usage
report. For task packs, the shipped footer is a useful output accounting line:

```sh runnable
dctx pack . --for 'Config' --budget 800
```

It reports `body_tokens`, `budget` and `dropped`, using estimated tokens rather
than a provider tokenizer. It is not a whole-session receipt. Save outputs
outside the selected tree, and compare repeated runs with identical inputs.
See [measurement evidence](https://www.dctx.internet.technology/docs/benchmark/) and
[CI/cache guidance](https://www.dctx.internet.technology/docs/modalities/#ci--prompt-cache-prefix-stability).

## Responsibilities

This table uses the scope contract's wording, with unshipped provisions marked
`(planned)`. Prebuilt archives with `SHA256SUMS`, cosign signatures, SBOM and
provenance are available; see [download verification](https://github.com/Eris-Margeta/dctx/blob/main/docs/VERIFYING.md).

| Level | dctx provides | You are responsible for |
|---|---|---|
| System binary | Release archives with cosign signatures, SBOM and provenance, cache caps, `dctx doctor`, journals (planned), receipts (planned) | Choosing roots, policy file, keeping one version on PATH |
| Project library | Protocol client with CLI byte parity checked in CI. Node and Python offer matching native packages; Go uses a separately supplied executable. | Pinning the executable version, setting project exclusions and delegating engine logic to the engine |
| Agent shell setup | CLI commands and `agent-setup` guidance | Choosing roots, bounding answers and measuring whole sessions |
| CI and cache | Byte-stable pack, prefix tiers (planned), deterministic exit codes | Pinning the binary, caching the index between runs, treating pack drift as a signal not noise |

For current CLI exclusions, use `.gitignore` and `.dctxignore`; the unified policy
file is planned. Agent session ids and general receipts in the responsibility
column describe planned integrations. The Rust facade exists today with explicit
host-supplied selection and storage policy; the project-library row describes
the Python, Node and Go wrappers, with Node available on npm. Existing pack prefix stability is distinct
from the planned layered prefix tiers.

## Two scopes, one binary

The following is the distribution contract for the project-library wrappers
and signed releases:

> The system `dctx` on PATH belongs to you and your agents. A binary installed by a project library lives inside that project (virtualenv, node_modules), pinned and managed by that package manager. Same signed engine, different owner. Interactive agents call the system binary; application code and CI call the project binary; a library never silently falls back to PATH.

Today, install the system binary from release archives. The Python, Node and Go
wrappers resolve an explicit path, `DCTX_BIN`, their own platform package
(Python and Node) or a versioned user cache. See [wrapper setup](#agent-builder-embedding-a-library)
for each installation path. The Rust facade runs in-process.

The CLI cache lives in `<cache-parent>/<engine-major.minor>/`. The parent is
`DCTX_CACHE_DIR` or the platform-specific `v2` cache root. Engine 1.3 ignores
the unscoped cache used before 1.3. Ordinary commands neither migrate nor
delete that data, and CLI cache commands target the current engine namespace
(see [scopes](https://github.com/Eris-Margeta/dctx/blob/main/docs/SCOPES.md#cache-isolation)). A version/path line in every pack is
planned. Today `dctx rpc` reports the engine version in `hello`, and `dctx doctor` lists the dctx
binaries visible from a directory. Check the executable path and version
explicitly, and use separate absolute `DCTX_CACHE_DIR` locations when two
installations of the same engine family must not share an index. Both future scopes should read the project's exclusions; today the
CLI loads ignore files while a Rust host supplies its own selection rules.

Continue with the [documentation index](https://github.com/Eris-Margeta/dctx/blob/main/docs/README.md), [modalities](https://www.dctx.internet.technology/docs/modalities/)
or [engine specification](https://www.dctx.internet.technology/docs/spec/).
