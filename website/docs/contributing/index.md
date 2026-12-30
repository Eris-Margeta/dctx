<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta -->
# Contributing to dctx

Read the [specification](https://www.dctx.internet.technology/docs/spec/), [crate map](https://www.dctx.internet.technology/docs/crate-map/) and
[Code of Conduct](https://github.com/Eris-Margeta/dctx/blob/main/CODE_OF_CONDUCT.md) before making changes. Project contributions
are licensed under [Apache-2.0](https://github.com/Eris-Margeta/dctx/blob/main/LICENSE), consistent with [NOTICE](https://github.com/Eris-Margeta/dctx/blob/main/NOTICE).

## Bugs, ideas and questions

Search existing [issues](https://github.com/Eris-Margeta/dctx/issues) before opening
one. Use the bug or feature template and keep reproductions small. Include the
commit or version, OS/architecture, build features, exact command, expected result
and actual result. Redact source code, paths, credentials and generated context
that you do not have permission to share.

Report suspected vulnerabilities privately using [SECURITY.md](https://www.dctx.internet.technology/security/),
rather than in an issue or pull request. For other questions, open an issue with
what you tried and the relevant documentation link.

## CLI development setup

CI tests use `DCTX_CI_RUST` from `tools/release/toolchain.env`; bump it intentionally each Rust release.

Use a recent stable Rust toolchain with Cargo; the workspace includes Rust 2024
crates. Clone the repository and run commands from its root:

```zsh
git clone https://github.com/Eris-Margeta/dctx
cd dctx
cargo build --locked -p dctx-cli
cargo run --locked -p dctx-cli -- --help
```

Cargo builds **`dctx-cli`**, while help text calls the tool **`dctx`**. See
[installation](https://www.dctx.internet.technology/docs/readme/#installation) for aliases and install choices.

Keep changes focused on the relevant crates and preserve unrelated work. The
[`dctx` facade](https://github.com/Eris-Margeta/dctx/tree/main/crates/dctx) serves the CLI and the desktop API; pure engine
crates should not acquire filesystem, network or process effects. The
[plugin guide](https://www.dctx.internet.technology/docs/plugins/) describes effect boundaries and current
runtime limitations.

## Evidence engine changes

Use the [code guidelines](https://github.com/Eris-Margeta/dctx/blob/main/docs/standards/CODE-GUIDELINES.md),
[Rust standards](https://github.com/Eris-Margeta/dctx/blob/main/docs/standards/RUST-STANDARDS.md) and
[evidence contracts](https://github.com/Eris-Margeta/dctx/blob/main/docs/design/evidence-v1/README.md) together. In
`crates/dctx/src/evidence/`, keep value types and invariants in `domain/`,
use cases in `application/`, effect contracts in `ports.rs`, and concrete
effect implementations in `adapters/`. Keep public entry points in the facade.
Application code coordinates ports. It passes verified facts, explicit times
and limits to domain rules. The CLI parses inputs, delegates to the facade and
formats results.

Review every evidence operation from its public entry point. Check that authority
and scope precede source reads and cache hits, and that failures preserve typed
refusals and omission reasons. Keep budgets, selection, cache validity, identity
and provenance in the engine. A CLI branch that implements one of those decisions
needs to move behind the facade. Verify both the accepted path and the refusal
through each changed entry point. Existing compatibility fixtures should retain
their expected outputs unless the change explicitly revises the contract.

## Validation

Start with the CLI and facade checks (some tests validate documentation):

```sh
cargo test -p dctx-cli -p dctx --locked
```

For evidence changes, `just architecture-check` runs the source boundary lint
and its fixtures with Python 3.11+ and no third-party packages. It checks the
evidence domain for common ambient effects and outward imports, and evidence CLI
modules for direct imports of lower-level engine APIs. Rust visibility and code
review still govern re-exports, macro expansion, application-to-port boundaries
and duplicated policy. `just evidence-check` adds formatting, warning-denied
Clippy and locked, offline facade and CLI tests. Cargo needs its dependencies
cached for the offline command. When changing a feature boundary, also exercise
the affected nondefault feature configuration with the commands in
[Testing](https://github.com/Eris-Margeta/dctx/blob/main/docs/TESTING.md).

Run [Holy Trinity Testing](https://github.com/Eris-Margeta/dctx/blob/main/docs/formal/dctx-evidence/README.md) with
`just trinity` for evidence lifecycle, delivery or accounting changes.
Keep the passing model, failing control and Rust regression together.
Track model-to-code revisions in the headers. If a counterexample
changes, explain which assumption changed and demonstrate the result
against the public API before updating the expected outcome.

Use `just evidence-host-check` for the optional sealed-input adapter and
journal. Keep host policy and credentials out of the standalone engine.
Check both the happy path and a lost event, stale grant, expired lease or
failed sink. Preserve the underlying uncertainty in the public result.

For documentation changes, install the Python dependencies using
[the website setup](https://github.com/Eris-Margeta/dctx/blob/main/tools/website/README.md), then run
`tools/website/.venv/bin/python tools/check-markdown-links.py`. It checks local
paths and heading anchors across public Markdown, including HTML and reference links.
[Testing](https://github.com/Eris-Margeta/dctx/blob/main/docs/TESTING.md) documents the full Linux/macOS/Windows matrix and
local commands. The current [CI workflow](https://github.com/Eris-Margeta/dctx/blob/main/.github/workflows/ci.yml) runs workspace
tests on stable Rust and MSRV, plus formatting, Clippy, Rust documentation,
licence, website and release checks. Run `cargo fmt --all -- --check` and document
public APIs. Follow [Rust house style](https://github.com/Eris-Margeta/dctx/blob/main/docs/STYLE.md) for the plugin boundaries.

When editing website source documents, regenerate `website/` and check it using
[the website instructions](https://github.com/Eris-Margeta/dctx/blob/main/tools/website/README.md). Before committing, use
`check.py --working-tree` to compare your regenerated files with an independent
build; CI compares committed output. Capture CLI examples only if output changed.

Desktop changes need their platform prerequisites and separate validation; see
[the desktop guide](https://github.com/Eris-Margeta/dctx/blob/main/apps/dctx-desktop/README.md). The root `just ci` recipe also
invokes desktop setup and is broader than the main CI jobs.

## Developer Certificate of Origin

Contributions use the [Developer Certificate of Origin](https://developercertificate.org)
(DCO) instead of a contributor license agreement. Sign off each commit to certify that
you wrote the change, or otherwise have the right to submit it under Apache-2.0:

```zsh
git commit -s
```

The `-s` flag adds a `Signed-off-by:` line with your name and email. Pull requests with
unsigned commits will be asked to amend them with `git commit --amend -s`, or to rebase
with `--signoff`.

## Pull requests

Create a focused branch from `main` and describe the problem, resulting behavior
and any compatibility or privacy impact. Add regression coverage for behavior
changes and update affected documentation. Check Markdown links and paths when
editing guides. Use clear commit messages, for example `fix(cli): reject empty
output paths`.

In the PR, list the commands you ran, their results, and any checks you could not
run. Include relevant OS/build features for platform-specific changes. Avoid
unrelated formatting, generated governance files, local caches, credentials and
private research artifacts. Maintainers may ask for a smaller change or additional
validation before merging. Pull requests, including forks, run on GitHub-hosted CI runners.

## CI stays green

A red workflow on `main` must be fixed within 24 hours; no CI may stay red longer than that.

Windows `map find` latency is gated relative, not absolute: the job builds the commit and fetches the
latest release, runs both interleaved on the same runner (7 rounds, same fixture), and fails when the
median-of-rounds cold p95 is more than 20% slower than the release or above 1000 ms. Missing the
500 ms target is a warning annotation in the job summary, not a failure.
