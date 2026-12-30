<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
<h1 align="center">dctx</h1>

<p align="center">
  <img src="https://github.com/Eris-Margeta/dctx/blob/main/docs/assets/dctx-header.svg" alt="dctx" width="100%">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-1.4.0-8b5cf6" alt="Version">
  <a href="https://github.com/Eris-Margeta/dctx/actions/workflows/ci.yml?query=branch%3Amain">
    <img src="https://github.com/Eris-Margeta/dctx/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI">
  </a>
  <a href="https://github.com/Eris-Margeta/dctx/blob/main/LICENSE">
    <img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License">
  </a>
  <img src="https://img.shields.io/badge/language-C%2FRust-orange" alt="C/Rust">
  <a href="https://github.com/sponsors/Eris-Margeta">
    <img src="https://img.shields.io/badge/sponsor-%E2%99%A5-ea4aaa?logo=githubsponsors&logoColor=white" alt="Sponsor dctx">
  </a>
  <a href="https://www.dctx.internet.technology/maintenance/">
    <img src="https://img.shields.io/badge/commercial-maintenance%20available-8b5cf6" alt="Commercial maintenance available">
  </a>
  <img src="https://img.shields.io/badge/telemetry-none-brightgreen" alt="No telemetry">
</p>

<p align="center">
  <a href="#source-evidence">Source evidence</a> •
  <a href="#holy-trinity-testing">Holy Trinity Testing</a> •
  <a href="#start-and-choose-your-path">Choose your path</a> •
  <a href="#which-mode">Which mode?</a> •
  <a href="#the-core-belief-prompt-processing-efficiency">Philosophy</a> •
  <a href="#installation">Installation</a> •
  <a href="#quick-start">Quick Start</a> •
  <a href="#what-the-output-looks-like">Output examples</a> •
  <a href="#use-as-a-library">Library</a> •
  <a href="#map-mode-context-for-agents">Map mode</a> •
  <a href="#security--privacy">Security & Privacy</a> •
  <a href="https://www.dctx.internet.technology/docs/spec/">Specification</a> •
  <a href="https://www.dctx.internet.technology/">Website</a>
</p>

<p>
  <strong>Deterministic Evidence and Context Engine</strong><br>
  dctx retrieves exact source bytes and assembles bounded project context locally. Use it from the terminal, pass its output to an agent, or embed the engine in your own tool.
</p>

---

As a heuristic, start with grep and narrow file reads on repos under about 200
files. On larger repos or multi-hop tasks, try dctx, especially when agents can
reuse one index. Measure the payoff on your own workload.

Run `dctx agent-setup --format agents` (or `--format claude`) for short rules to paste into `AGENTS.md` or `CLAUDE.md`.

## Holy Trinity Testing

Can a receiver reuse a fragment after its context resets? dctx uses
[Holy Trinity Testing](https://github.com/Eris-Margeta/holy-trinity-testing)
to check questions like this. **TLA+** explores event orderings, **Lean 4**
proves rules for reuse and accounting, and **Bend 2** predicts outcomes that
Rust tests replay. Each check has a deliberately broken case that must fail.
See the [models and local commands](https://github.com/Eris-Margeta/dctx/blob/main/docs/formal/dctx-evidence/README.md)
to run `just trinity`. The [testing dependencies](https://github.com/Eris-Margeta/dctx/blob/main/tools/testing-dependencies.json)
pin the upstream CLI, Bend interpreter and TLC. Only dctx-specific models,
failure cases and integration code live here.

## Project status

**dctx is not yet stable and not enterprise-ready.** Until version 2.0,
expect breaking changes. Pin the version when using dctx in scripts or tooling.
See the [changelog](https://www.dctx.internet.technology/changelog/) for compatibility changes.

### CI status

Every workflow below runs on every push to `main` and on every pull request, so each commit shows all of its checks. A release is refused unless every check on the commit is green ([`tools/release/require-green-ci.sh`](https://github.com/Eris-Margeta/dctx/blob/main/tools/release/require-green-ci.sh)). CI may stay red for at most 24 hours ([CONTRIBUTING](https://www.dctx.internet.technology/docs/contributing/#ci-stays-green)).

| Workflow | Status on `main` |
| --- | --- |
| CI (format, lint, docs, release gates and Linux/macOS tests) | [![CI (format, lint, docs, release gates and Linux/macOS tests)](https://github.com/Eris-Margeta/dctx/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Eris-Margeta/dctx/actions/workflows/ci.yml?query=branch%3Amain) |
| Holy Trinity Testing (TLA+, Lean 4 and Bend 2) | [![Holy Trinity Testing](https://github.com/Eris-Margeta/dctx/actions/workflows/holy-trinity.yml/badge.svg?branch=main)](https://github.com/Eris-Margeta/dctx/actions/workflows/holy-trinity.yml?query=branch%3Amain) |
| Go package | [![Go package](https://github.com/Eris-Margeta/dctx/actions/workflows/go.yml/badge.svg?branch=main)](https://github.com/Eris-Margeta/dctx/actions/workflows/go.yml?query=branch%3Amain) |
| npm transport | [![npm transport](https://github.com/Eris-Margeta/dctx/actions/workflows/npm.yml/badge.svg?branch=main)](https://github.com/Eris-Margeta/dctx/actions/workflows/npm.yml?query=branch%3Amain) |
| Python packages | [![Python packages](https://github.com/Eris-Margeta/dctx/actions/workflows/python-packages.yml/badge.svg?branch=main)](https://github.com/Eris-Margeta/dctx/actions/workflows/python-packages.yml?query=branch%3Amain) |
| Performance regression guard | [![Performance regression guard](https://github.com/Eris-Margeta/dctx/actions/workflows/performance.yml/badge.svg?branch=main)](https://github.com/Eris-Margeta/dctx/actions/workflows/performance.yml?query=branch%3Amain) |
| Parser fuzz smoke | [![Parser fuzz smoke](https://github.com/Eris-Margeta/dctx/actions/workflows/fuzz-smoke.yml/badge.svg?branch=main)](https://github.com/Eris-Margeta/dctx/actions/workflows/fuzz-smoke.yml?query=branch%3Amain) |
| Reproducible Linux release archive | [![Reproducible Linux release archive](https://github.com/Eris-Margeta/dctx/actions/workflows/reproducible.yml/badge.svg?branch=main)](https://github.com/Eris-Margeta/dctx/actions/workflows/reproducible.yml?query=branch%3Amain) |

Release-only workflows (they run on release tags or by hand, never per commit): [Release](https://github.com/Eris-Margeta/dctx/actions/workflows/release.yml), [Release Desktop App](https://github.com/Eris-Margeta/dctx/actions/workflows/release-desktop.yml), [Build and validate website](https://github.com/Eris-Margeta/dctx/actions/workflows/deploy-site.yml).

## Installation

**System binary — available now.** Download the archive for your OS and architecture
from [GitHub Releases](https://github.com/Eris-Margeta/dctx/releases/tag/v1.4.0),
compare its SHA-256 with the matching entry in `SHA256SUMS`, extract it, and put
`dctx` on `PATH`. The maintained targets are Linux and macOS on x64 and
ARM64. Version 1.4 adds exact evidence and uses a fresh 1.4 cache directory.
Releases after 1.2.0 also ship cosign signatures,
a CycloneDX SBOM, build provenance and offline bundles; see
[verification, provenance and offline installation](https://github.com/Eris-Margeta/dctx/blob/main/docs/VERIFYING.md).

```sh runnable
dctx --version
```

- **Go.** Use a [checkout and a local `go.mod` replacement](https://github.com/Eris-Margeta/dctx/blob/main/packages/go/README.md)
  for the module, and set `DCTX_BIN` to a matching release executable. Module
  publication is pending.
- **Python.** Install the [wrapper and matching platform wheels](https://github.com/Eris-Margeta/dctx/blob/main/packages/python/README.md)
  from CI wheel artifacts. PyPI publication is pending.
- **Node.** The npm release is independent. Run `npm install @tejl/dctx@1.3.2 --save-exact`, then `npx @tejl/dctx --version` to
  check it. The [shim](https://github.com/Eris-Margeta/dctx/blob/main/packaging/npm/dctx/README.md) pins optional native packages for Linux and macOS.
  npm selects the package for your architecture.
- **Rust.** Use the [facade](https://www.dctx.internet.technology/docs/modalities/#rust-library-embed-the-facade)
  from tagged Git.

Follow [the safe path in ten minutes](https://www.dctx.internet.technology/docs/start/#safe-path-in-ten-minutes)
for one project, CLI setup and whole-session measurement.

<!-- output:begin -->
<!-- Generated by scripts/render_readme.py from tools/website/data/demo.json. -->

## What the output looks like

These are real runs on the tiny [kiosk sample](https://github.com/Eris-Margeta/dctx/tree/main/tools/website/sample), captured by [capture.py](https://github.com/Eris-Margeta/dctx/blob/main/tools/website/capture.py) from the release binary. Commands run inside a copy named `kiosk`. For source builds, the executable is `dctx-cli` (or define a `dctx` alias).

### Pack a project

The header explains the format, the tree assigns IDs, and file blocks carry paths and line counts. The first 40 output lines follow; only the tail is omitted. `.env` is listed without its contents.

```text
$ dctx pack .
[DCTX_LLM_CONTEXT_SNAPSHOT_V1]
[DIRECTORY:kiosk]
<INSTRUCTIONS>
1. Manifest: The <DIRECTORY_TREE> section lists all files.
   - Each entry: [TYPE] RELATIVE_PATH (ID:UNIQUE_ID)
   - TYPE is [D] for directory, [F] for file.
2. Content Access: To read a specific file:
   - Find its UNIQUE_ID from the directory tree.
   - Search for the marker: <FILE_CONTENT_START ID="UNIQUE_ID">
   - The content is between this marker and </FILE_CONTENT_END ID="UNIQUE_ID">
</INSTRUCTIONS>
<DIRECTORY_TREE>
[D]  (ID:ROOT)
  [F] .env (ID:F001)
  [F] .gitignore (ID:F002)
  [F] Cargo.toml (ID:F003)
  [F] README.md (ID:F004)
  [F] config.toml (ID:F005)
  [D] src (ID:D006)
    [F] src/main.rs (ID:F007)
    [F] src/store.rs (ID:F008)
    [F] src/util.rs (ID:F009)
  [D] tools (ID:D010)
    [F] tools/report.py (ID:F011)
  [D] web (ID:D012)
    [F] web/app.ts (ID:F013)
    [F] web/format.ts (ID:F014)
</DIRECTORY_TREE>
<FILE_CONTENT_START ID="F001" PATH=".env" LINES="0">
[Content omitted by pattern rules]
</FILE_CONTENT_END ID="F001">
<FILE_CONTENT_START ID="F002" PATH=".gitignore" LINES="2">
target/

</FILE_CONTENT_END ID="F002">
<FILE_CONTENT_START ID="F003" PATH="Cargo.toml" LINES="9">
[package]
name = "kiosk"
version = "0.1.0"
edition = "2021"
… (147 more lines)
```

### Find a symbol, then read it

Pass the exact ID from `find` to `read` to get its metadata and verified source bytes:

```text
$ dctx map find greet
# kiosk find
s:src/util.rs#greet	fn	L2-4
s:web/app.ts#renderGreeting	fn	L10-12
```

```text
$ dctx map read 's:src/util.rs#greet'
# kiosk read
s:src/util.rs#greet	fn	src/util.rs
pub fn greet(name: &str) -> String {
    format!("Hello, {}!", title_case(name))
}
```

For structured consumption, `--json` puts the same source bytes in `source_utf8` (one JSON line, shown verbatim):

```text
$ dctx map read 's:src/util.rs#greet' --json
{"v":2,"place":"kiosk","verb":"read","freshness":{"mode":"strict","state":"verified"},"precision":{"coverage":"syntax","completion":"complete","parser":"dctx-lex-rust/syn-3.0.9"},"records":[{"id":"s:src/util.rs#greet","kind":"fn","path":"src/util.rs","lines":[2,4],"summary":"The greeting shown on the kiosk screen.","summary_source":"doc","signature":null,"span":[44,126],"source_utf8":"pub fn greet(name: &str) -> String {\n    format!(\"Hello, {}!\", title_case(name))\n}","edge":null,"direction":null,"target":null,"confidence":null}],"more":0,"next":null}
```

### Pack for a task

`--for` uses the task terms to select find results, neighbors and source reads. `--budget 800` bounds estimated output tokens, not scan size; the footer reports usage and dropped records.

```text
$ dctx pack . --for 'greet store' --budget 800
# dctx pack --for budget=800 terms=2
## find greet
s:src/util.rs#greet	fn	L2-4
s:web/app.ts#renderGreeting	fn	L10-12
## find store
s:src/store.rs#Order	struct	L4-8
s:src/store.rs#checksum	fn	L22-24
s:src/store.rs#encode	fn	L17-19
## neighbors s:src/util.rs#greet
calls:in:s:src/main.rs#main	fn	src/main.rs	L7
calls:out:s:src/util.rs#title_case	fn	src/util.rs
contains:in:m:src/util.rs	module	src/util.rs
## neighbors s:src/store.rs#Order
contains:in:m:src/store.rs	module	src/store.rs
## read s:src/util.rs#greet
s:src/util.rs#greet	fn	src/util.rs
pub fn greet(name: &str) -> String {
    format!("Hello, {}!", title_case(name))
}
## read s:src/store.rs#Order
s:src/store.rs#Order	struct	src/store.rs
pub struct Order {
    pub id: u32,
    pub item: String,
    pub qty: u32,
}
# end body_tokens=223 budget=800 dropped=0
```
<!-- output:end -->

## Which mode?

- [Exact source evidence](https://www.dctx.internet.technology/docs/evidence/) retrieves a known byte range with its source location and identity.
- [Named context](https://www.dctx.internet.technology/docs/context/) gathers the source for a file, symbol name or stable ID and a bounded set of related records.
- [Project and task packs](#what-the-output-looks-like) collect selected files or lexical matches into a document. [Templates](https://www.dctx.internet.technology/docs/templates-contract/) control the layout of project packs.
- [CLI and one-off chat](https://www.dctx.internet.technology/docs/modalities/#human-one-off-pack-to-clipboard): pack selected source for a prompt or use the interactive terminal.
- [Agents, short tasks](https://www.dctx.internet.technology/docs/modalities/#short-agent-task-grep-can-be-enough): compare with grep plus narrow file reads first.
- [Agents, long sessions and huge trees](https://www.dctx.internet.technology/docs/modalities/#huge-trees-scope-before-indexing): scope the root, find symbols and read exact source.
- [Libraries](https://www.dctx.internet.technology/docs/modalities/#rust-library-embed-the-facade) cover the Rust facade and [wrapper installs](https://www.dctx.internet.technology/docs/modalities/#python-node-and-go-wrappers) from a Go checkout, Python wheel artifacts or the scoped npm package.
- [CI and prompt caching](https://www.dctx.internet.technology/docs/modalities/#ci--prompt-cache-prefix-stability): pin inputs and measure byte stability and provider cache behavior.
- [Desktop](https://www.dctx.internet.technology/docs/modalities/#desktop-app-tauri-preview-today): build the Tauri 0.11 preview; the GPUI rebuild is planned.

## Measured, in the open

<!-- bench:begin -->
<!-- Generated by scripts/render_readme.py. Whole-session results: docs/BENCHMARK-20261111.md; historical timing: docs/research/bench-3way-20261030/results/run7-53f8b6b/aggregate.json. -->

The baseline is **grep plus reading files**.

On 12 November 2026, the dctx harness-prefix pack (P) reached 70.91% median strict citation recall versus 19.34% for grep plus file reads across 20 questions and three repeats per arm (300 graded answers across five arms). Median list-price token cost per question was $0.195418 versus $0.179670 for grep (+8.8%). The pack missed the prespecified target of at least 15% lower cost per question.

[Whole-session benchmark and method](https://github.com/Eris-Margeta/dctx/blob/main/docs/BENCHMARK-20261111.md). The study used one corpus and one model. As a heuristic, start with grep and narrow file reads on repos under about 200 files. A shared dctx index may pay off on larger repos or multi-hop tasks when agents reuse it. Measure that payoff on your own workload.

Historical cold indexing of six benchmark corpora took dctx 0.13–1.20 s on one Linux x86_64 runner. This measures CLI wall time, not agent completion time or session cost.

[Choosing how to use dctx](https://www.dctx.internet.technology/docs/modalities/) covers scoping and CLI usage. [Measurement evidence](https://www.dctx.internet.technology/docs/benchmark/) describes what was measured (tool-output bytes and estimated tokens); other-tool protocols are retained only as secondary historical notes.
<!-- bench:end -->

## Start and choose your path

dctx is an advanced tool with several ways to use it. Used well, it cuts irrelevant text from selected tool answers. It does not save tokens by default; savings depend on a system reusing byte-identical, prefix-stable context. Extra calls can add tokens. If you are new, follow the safe path: one project, the system binary, direct CLI commands. Measure before you change anything.

[What dctx is](https://www.dctx.internet.technology/docs/start/), [four user paths](https://www.dctx.internet.technology/docs/start/#choose-your-path),
[responsibilities](https://www.dctx.internet.technology/docs/start/#responsibilities), and
[two scopes, one binary](https://www.dctx.internet.technology/docs/start/#two-scopes-one-binary) explain setup and
ownership. The [documentation index](https://github.com/Eris-Margeta/dctx/blob/main/docs/README.md) groups modalities, scopes,
engine behavior, reference material, trust and evaluator evidence.

Selection ranks lexical matches and returns context within the requested budget.
Use a scoped root for large folders because answer budgets limit output size.
Measure provider cache hits and whole-session cost on your workload. See the
[current limits](https://www.dctx.internet.technology/docs/modalities/) and [specification](https://www.dctx.internet.technology/docs/spec/).

## The core belief: prompt-processing efficiency

Send fewer relevant bytes, keep their order stable, and verify exact source.
dctx does not use embeddings; it selects lexical symbols and document sections.

- **Bounded**: map answers use estimated token budgets and whole records.
- **Deterministic**: identical source snapshots and requests give identical bytes.

Read the [philosophy](https://www.dctx.internet.technology/why/) and its
[testable constraints](https://www.dctx.internet.technology/docs/spec/#2-the-core-belief-prompt-processing-efficiency).

## Quick Start

Create an empty directory named `dctx-demo` and run this inside it (POSIX shell):

```sh runnable
printf 'def hello(name):\n    return f"Hello, {name}!"\n' > hello.py
dctx map skeleton hello.py
```

Use the [safe path](https://www.dctx.internet.technology/docs/start/#safe-path-in-ten-minutes) or the
[runnable pack and map example](https://github.com/Eris-Margeta/dctx/blob/main/examples/README.md). For repeated agent work,
see [Map mode: context for agents](https://www.dctx.internet.technology/docs/map-mode/).

## Source evidence

Use the CLI from version 1.4 or a matching [source build](#from-source). From a project root
containing a `src/lib.rs` file of at least 14 bytes, read bytes 0 through 13:

```sh
dctx evidence --place . --range src/lib.rs 0 14 --max-bytes 8192
```

See the [evidence command guide](https://www.dctx.internet.technology/docs/evidence/) for range semantics and limits.
Use `--excerpt` for the cited text alone. The [real-project measurements](https://github.com/Eris-Margeta/dctx/blob/main/docs/REAL-PROJECTS.md)
compare first and repeated lookups, full packets and cited text on macOS and Linux.

If you only know a Rust function name, search a directory for one top-level
`pub fn`. In the memchr crate, `dctx evidence --find-fn src memchr2 --facts`
returns the file, byte offsets and parsed parameter counts. Choose
`--signature` for the header or leave off both flags for the body.
Keep `--find-stdio src` open for repeated lookups. See the
[finder limits](https://www.dctx.internet.technology/docs/evidence/#find-a-rust-function-by-name) and
[eight-machine comparison](https://github.com/Eris-Margeta/dctx/blob/main/docs/REAL-PROJECTS.md) before choosing a route.

## Map mode: context for agents

From this repository's root:

```sh runnable
dctx map find "Session"
```

Read exact IDs from the result with `dctx map read 'ID' --json`.
See the [map guide](https://www.dctx.internet.technology/docs/map-mode/) for commands, budgets and limits.

## From source

Requires Rust 1.91 or newer.

```sh
git clone https://github.com/Eris-Margeta/dctx
cd dctx
cargo build --locked --release -p dctx-cli
./target/release/dctx-cli --version
alias dctx="$PWD/target/release/dctx-cli"
```

Cargo builds `dctx-cli`. Release archives supply `dctx`. For a local source installation, use
`cargo install --locked --path crates/dctx-cli` and `alias dctx=dctx-cli`.
See [CI coverage and desktop exclusions](https://github.com/Eris-Margeta/dctx/blob/main/docs/TESTING.md).

## Use as a library

The public Rust entry point is the [`dctx` facade](https://github.com/Eris-Margeta/dctx/tree/main/crates/dctx), available from
Git now; **crates.io publication is pending**.

```toml
[dependencies]
dctx = { git = "https://github.com/Eris-Margeta/dctx", tag = "v1.4.0" }
```

This example is generated from the [workspace doctest](https://github.com/Eris-Margeta/dctx/blob/main/examples/library/README.md):

<!-- library:begin -->
```rust
use dctx::{memory::{CancelFlag, FixedClock, MemorySource}, *};
let mut source = MemorySource::new();
source.insert_file("hello.rs", b"pub fn hello() {}\n", 0)?;
let mut session = Session::builder(source).clock(FixedClock(Timestamp(0)))
    .cancellation(std::sync::Arc::new(CancelFlag::new())).ceiling(HostCeiling::base())
    .selection(SelectionPolicy::from_texts(&RuleTexts::default())).grants(HostGrants::PermitAll)
    .storage(StoragePolicy::Ephemeral { max_bytes: 8 * 1024 * 1024 }).place("demo").view("pack").build()?;
let mut output = VecSink::new();
session.pack(&PackRequest::new(), &mut output)?;
println!("{}", std::str::from_utf8(output.as_bytes())?);
```
<!-- library:end -->

The host supplies selection rules and storage policy; `FsSource` does not
load `.gitignore` automatically. Read the
[library integration boundary](https://www.dctx.internet.technology/docs/modalities/#rust-library-embed-the-facade)
before embedding it. The [Go, Python and Node installation instructions](#installation)
cover the wrappers over `dctx rpc`. CI tests their byte parity with the CLI.

## Versioned pack JSON

For a pinned external runtime, use `dctx pack --for 'fix alpha_body' --json`.
The `schema` field is `dctx.pack/1`; `dctx pack --schema` prints the shipped
[JSON Schema](https://github.com/Eris-Margeta/dctx/blob/main/schemas/dctx.pack-1.schema.json). Every included source fragment
carries its relative path, exact byte and line bounds, content SHA-256, and the
pack's source snapshot identity. Unknown source commits are explicitly `null`.

Within this contract, additive changes increment the minor schema version;
breaking changes require a new major schema ID. See the
[pack contract and offline reproducible-build recipe](https://github.com/Eris-Margeta/dctx/blob/main/docs/PACK-SCHEMA.md)
for span conventions, validation, and the two-build proof.

## CLI Reference

```
Usage: dctx <COMMAND> [OPTIONS]
       dctx pack [PATH] [--output PATH] [--clipboard] [--json]
       dctx pack [PATH] --for <TEXT> [--budget TOKENS]
       dctx map <map|find|neighbors|explain|read|skeleton|grep|hubs|path> [--json]
       dctx evidence [--place PATH] --range FILE START END [--max-bytes N] [--excerpt]
       dctx evidence [--place PATH] --declaration FILE SYMBOL [--max-bytes N] [--excerpt]
       dctx context TARGET [--place PATH] [--budget N] [--json] [--session ID --dedupe]
       dctx rpc
       dctx read <TARGET> [OPTIONS]
       dctx languages [--json|--markdown]
       dctx doctor [--json]
       dctx cache status [--json] [--root PATH]
       dctx cache gc [--dry-run] [--root PATH] [--max-bytes N]
       dctx cache purge --root PATH [--dry-run] [--yes]
       dctx cache purge --all [--dry-run] [--yes]
       dctx cache config [auto on|off] [--max-bytes N] [--ttl-days N]
       dctx cache auto [--json]
       dctx template build <PATH> [--output PATH]
       dctx template list [--dir PATH]
       dctx plugin search|install|list|info|enable|disable|remove|update|verify
       dctx git <status|protect>

Pack filters:
  --ext <extensions>    Only files with these extensions (comma-separated)
  --binary              Include binary files (omitted by default)
  --empty               Only 0-byte files
  --non-empty           Only files with content
  --large <MB>          Only files larger than this many megabytes
  --small <MB>          Only files smaller than this many megabytes
  --hidden              Only hidden files and directories
  --debug-ignored       List ignored directories without reading them
  --include <pattern>   Only files matching this ignore-rule glob (repeatable)
  --exclude <pattern>   Drop files matching this ignore-rule glob (repeatable)
  --output, -o <path>   Write the page to one file
  --clipboard, -c       Copy the page to the clipboard
  --json                Summary report; with --for, versioned dctx.pack/1 JSON
  --schema              Print the pack --for JSON schema without reading a project
  --tree-stamps=on|off  MOD: timestamp on tree lines (default off; on = the 1.0.0 text)
Task context (agent cards):
  --for <text>          Map find on the names in <text>, then neighbors and read of the best hits
  --budget <tokens>     With --for: estimated-token cap, 100..100000 (default 3000)
```

- `dctx context` returns ranked context for a file, symbol name or stable node id;
  repeated targets in one call share a delivery session.
- `dctx rpc` serves the versioned engine protocol used by the language wrappers
  ([protocol](https://github.com/Eris-Margeta/dctx/blob/main/docs/protocol/README.md)); send `hello` first.
- `dctx read` is `dctx map read`. `dctx map export` writes the whole graph as JSON or Mermaid.
- `dctx languages` lists every supported language and its tier.
- `dctx doctor` lists visible dctx binaries, their scopes, SHA-256 checksums and
  cache sizes, without network access or cache changes.

Run `dctx --help`, `dctx pack --help` and `dctx map --help` for the complete
reference and `dctx --version --verbose` for feature and precision limits.


See [map commands and limits](https://www.dctx.internet.technology/docs/map-mode/),
[exit codes](https://www.dctx.internet.technology/docs/exit-codes/),
[templates](https://www.dctx.internet.technology/docs/templates-contract/), and [plugins](https://www.dctx.internet.technology/docs/plugins/).
Native plugin launch is currently refused by the product host; consent alone
does not enable it. Organization policy and `dctx policy explain` are planned.

### Language tiers


`dctx languages` prints this table (`--json` for tools, `--markdown` for this block) from the one registry that also drives `dctx --version --verbose`; a test fails when the block below differs from it.

- **full**: symbols and call edges. Call edges are lexical, not type-resolved: they come from names, scopes and imports, never from a type checker, and ambiguous references are dropped.
- **outline**: symbols only; no call edges are promised. Shell function bodies can yield same-file call guesses, but v1 does not promise shell call edges.
- **docs**: headed sections.
- **Confidence**: `guess` marks the heuristic outline families, and every record from those files carries confidence `guess`; `structural` means a dedicated lexer or deterministic document rules.

<details><summary>Full language table</summary>

<!-- languages:begin -->
| Language | Tag | Files | Tier | Confidence |
|---|---|---|---|---|
| Rust | `rust` | `.rs` | full | structural |
| JavaScript | `javascript` | `.js`, `.mjs`, `.cjs`, `.jsx` | full | structural |
| TypeScript/TSX | `typescript` | `.ts`, `.mts`, `.cts`, `.tsx` | full | structural |
| Python | `python` | `.py`, `.pyi` | full | structural |
| Go | `go` | `.go` | full | structural |
| Java | `java` | `.java` | full | structural |
| C/C++ | `c` | `.c`, `.h`, `.cc`, `.cpp`, `.cxx`, `.hpp`, `.hh` | full | structural |
| C# | `csharp` | `.cs` | full | structural |
| Kotlin | `kotlin` | `.kt`, `.kts` | full | structural |
| Ruby | `ruby` | `.rb`, `.rake`, `.gemspec`, `Rakefile`, `Gemfile` | full | structural |
| PHP | `php` | `.php`, `.phtml`, `.inc` | full | structural |
| Swift | `swift` | `.swift` | full | structural |
| Vue/Svelte/Astro/HTML script blocks | `web` | `.vue`, `.svelte`, `.astro`, `.html`, `.htm` | full | structural |
| Scala | `scala` | `.scala`, `.sc` | full | guess |
| Dart | `dart` | `.dart` | full | guess |
| Zig | `zig` | `.zig` | full | guess |
| Solidity | `solidity` | `.sol` | full | guess |
| Gleam | `gleam` | `.gleam` | full | guess |
| Fortran | `fortran` | `.f90`, `.f95`, `.f03`, `.f08`, `.f`, `.for` | full | guess |
| Perl | `perl` | `.pl`, `.pm`, `.t`, `.psgi` | full | guess |
| Groovy | `groovy` | `.groovy`, `.gradle` | full | guess |
| PowerShell | `powershell` | `.ps1`, `.psm1`, `.psd1` | full | guess |
| Elixir | `elixir` | `.ex`, `.exs` | full | guess |
| Lua | `lua` | `.lua` | full | guess |
| OCaml | `ocaml` | `.ml`, `.mli` | full | guess |
| R | `r` | `.r` | full | guess |
| Julia | `julia` | `.jl` | full | guess |
| Haskell | `haskell` | `.hs` | full | guess |
| Erlang | `erlang` | `.erl`, `.hrl` | full | guess |
| Verilog/SystemVerilog | `verilog` | `.v`, `.vh`, `.sv`, `.svh` | full | guess |
| Terraform/HCL | `hcl` | `.tf`, `.tfvars`, `.hcl` | full | guess |
| SQL | `sql` | `.sql`, `*.sql.in` | full | guess |
| Clojure | `clojure` | `.clj`, `.cljs`, `.cljc`, `.edn` | full | guess |
| Common Lisp | `lisp` | `.lisp`, `.lsp`, `.cl` | full | guess |
| Scheme | `scheme` | `.scm`, `.ss` | full | guess |
| Emacs Lisp | `elisp` | `.el` | full | guess |
| JSON/JSONC/TOML/YAML | `config` | `.json`, `.jsonc`, `.toml`, `.yaml`, `.yml` | outline | structural |
| Shell | `shell` | `.sh`, `.bash`, `.zsh`, `.bats` | outline | guess |
| Makefile | `make` | `.mk`, `Makefile`, `GNUmakefile` | outline | guess |
| Dockerfile | `docker` | `Dockerfile`, `Containerfile` | outline | guess |
| Protobuf | `proto` | `.proto` | outline | guess |
| Pascal | `pascal` | `.pas`, `.pp`, `.dpr` | outline | guess |
| GraphQL | `graphql` | `.graphql`, `.gql` | outline | guess |
| Nix | `nix` | `.nix` | outline | guess |
| Markdown | `markdown` | `.md`, `.markdown` | docs | structural |
| Plain text | `text` | `.txt` | docs | structural |
| reStructuredText | `rst` | `.rst` | docs | structural |
| AsciiDoc | `asciidoc` | `.adoc`, `.asciidoc` | docs | structural |
| Org | `org` | `.org` | docs | structural |
| LaTeX | `tex` | `.tex` | docs | structural |
<!-- languages:end -->

</details>


## Security & Privacy

Pack and map run locally and have **no telemetry**, **call no model** and
**make no network calls**. Selection happens before any byte is read, hashed,
parsed or cached, and is checked again before output leaves the engine.

| Rule file | Behaviour |
|---|---|
| `.gitignore`, `.dctxignore`, global ignore file | Excluded from normal selection; `--debug-ignored` shows ignored path metadata without reading content |

The global ignore file is `<config dir>/dctx/ignore`: `$XDG_CONFIG_HOME/dctx/ignore`
or `~/.config/dctx/ignore`.
dctx does not read Git metadata, so `.git/info/exclude` and Git's
`core.excludesFile` are **not** applied: copy those patterns into `.dctxignore` or
the global ignore file when they must keep files out of a pack.

`DCTX_INDEX_IGNORED=1` skips those ignore texts, so leave it unset when relying
on them. Built-in sensitive-file and `.git` exclusions still apply.

Sensitive files such as `.env`, private keys and credentials are omitted from
content reads even with ignore negations; pack may list their names.
`.git` at any depth is never listed or read by map, and is never read by pack.
Symlinks are never followed; final-component file opens use `O_NOFOLLOW`.
dctx decides by file name only: a secret pasted into an ordinary source file
is not detected. Inspect context before sharing it.
The [privacy contract and deny list](https://www.dctx.internet.technology/docs/privacy/)
and [map privacy guide](https://www.dctx.internet.technology/docs/map-mode/#index-cache-and-privacy) explain
the boundary. Report vulnerabilities privately through [SECURITY.md](https://www.dctx.internet.technology/security/).

The [release check](https://github.com/Eris-Margeta/dctx/blob/main/scripts/release-check.sh) tests socket activity under
`strace -f` and reports SKIP where tracing cannot run. Plugin network and
organization policy designs in the spec include planned features;
see [current plugin limits](https://www.dctx.internet.technology/docs/plugins/#what-is-not-yet-available).

## Open source and maintenance

dctx and its desktop app are licensed under [Apache-2.0](https://github.com/Eris-Margeta/dctx/blob/main/LICENSE).
Copyright © 2026 Eris Margeta Kurdali. For licensing inquiries, contact
[eris.margeta@gmail.com](mailto:eris.margeta@gmail.com).
Every modality stays open. [GitHub Sponsors](https://github.com/sponsors/Eris-Margeta)
and [maintenance agreements](https://www.dctx.internet.technology/maintenance/) fund upkeep without changing the
license. See [trademark policy](https://www.dctx.internet.technology/trademark/), [NOTICE](https://github.com/Eris-Margeta/dctx/blob/main/NOTICE),
[Rust dependencies](https://github.com/Eris-Margeta/dctx/blob/main/THIRD_PARTY.md) and [npm dependencies](https://github.com/Eris-Margeta/dctx/blob/main/THIRD_PARTY_NPM.md).

## Where it comes from

dctx started in 2025 as `dircontxt` in C and was rewritten in Rust in 2026.
The [changelog](https://www.dctx.internet.technology/changelog/) and [`legacy-c/`](https://github.com/Eris-Margeta/dctx/tree/main/legacy-c) preserve that history.

## Contributing

Read [CONTRIBUTING.md](https://www.dctx.internet.technology/docs/contributing/), the [specification](https://www.dctx.internet.technology/docs/spec/) and
[crate map](https://www.dctx.internet.technology/docs/crate-map/).

[Website](https://www.dctx.internet.technology/) ·
[Documentation](https://github.com/Eris-Margeta/dctx/blob/main/docs/README.md) ·
[For AI evaluators](https://github.com/Eris-Margeta/dctx/blob/main/docs/README.md#for-ai-evaluators) ·
[llms-small.txt](https://www.dctx.internet.technology/llms-small.txt) ·
[llms.txt](https://www.dctx.internet.technology/llms.txt) ·
[llms-full.txt](https://www.dctx.internet.technology/llms-full.txt)
