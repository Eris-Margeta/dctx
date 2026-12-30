<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# DCTX dependency inventory

The v1.4.0 CLI installs as a single binary. Ordinary file, map, evidence and RPC
operations work offline. Clipboard output uses a system helper. The Rust core
uses only the standard library. The facade and CLI include third-party code.

## Release profiles

Each entry counts distinct third-party package and version pairs reached by
normal Cargo edges, including transitive dependencies and procedural macros.
Build-only edges, development dependencies, workspace crates and desktop
packages are excluded. These counts describe the source graph. The linker
can remove unused code.

| Profile | Apple ARM64 | Apple x64 | Linux ARM64 musl | Linux x64 musl |
| --- | ---: | ---: | ---: | ---: |
| `dctx-core` | 0 | 0 | 0 | 0 |
| `dctx` default | 18 | 18 | 22 | 22 |
| `dctx` without defaults | 17 | 17 | 16 | 16 |
| `dctx-cli` default | 47 | 48 | 51 | 52 |
| `dctx-cli` strict | 47 | 48 | 47 | 48 |

The counts match v1.3.2. To reproduce a cell, select its target and profile.
For strict CLI add `--no-default-features --features strict` to `cargo tree`.

```sh
cargo tree --locked -p dctx-cli --target aarch64-apple-darwin --edges normal --prefix none --format '{p}' |
  awk '!/ \(\// {print $1, $2}' | LC_ALL=C sort -u | wc -l
```

## Why dependencies remain

- `dctx-map-query` supplies CLI request types. Its store brings in `rusqlite`
  and bundled SQLite. Separating request types would let the CLI avoid
  compiling a store it does not use for those requests.
- `dctx-lex-rust` uses `syn`. The Rust parser and the derivation macros
  currently resolve different major versions.
- `serde`, `serde_json` and `schemars` support data formats and RPC. Some
  lexers enable `dctx-map-model`'s JSON feature transitively.
- `rustix` supports filesystem behavior. Default Linux plugin confinement
  also uses `landlock` and `seccompiler`. Strict disables plugin execution.
- `dctx-plugin-distribution` depends on `dctx-ed25519` in both CLI profiles.
  The verifier retains the reviewed `ed25519-dalek` implementation.

See [Rust licenses](../THIRD_PARTY.md) and the [locked dependency paths](../scripts/zero_dep_allow.txt).
`python3 scripts/check_zero_dep.py` checks that conservative inventory across
targets and optional features. Its 138 approved entries include locked
dependencies outside any one profile. A pass means the inventory matches.
Website build tools, the desktop preview and testing tools have separate
requirements and do not enter the native CLI graph.
