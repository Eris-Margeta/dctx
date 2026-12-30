<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Working in dctx

Read [CONTRIBUTING.md](CONTRIBUTING.md), the [crate map](docs/CRATE-MAP.md), the
[code guidelines](docs/standards/CODE-GUIDELINES.md) and the
[Rust standards](docs/standards/RUST-STANDARDS.md). Use [SPEC.md](docs/SPEC.md)
for existing contracts and the [evidence design](docs/design/evidence-v1/README.md)
for the staged evidence engine. Check the current entry point and the tests
that exercise it before changing behavior. Preserve unrelated work and keep
edits limited to the requested scope.

## Evidence engine

- Keep domain rules and value types in `crates/dctx/src/evidence/domain/`.
  Supply facts, clocks and policies as values. Use explicit ports for effects.
- Put use cases in `application/`, effect contracts in `ports.rs` and concrete
  implementations in `adapters/` under the evidence module. Use the smallest
  visibility needed and expose supported entry points through the facade.
- Keep the evidence CLI focused on parsing, construction of public requests,
  delegation, and transport formatting. Keep selection, authorization,
  budget accounting, cache validity and receipt transitions in the engine.
- Check authorization before source or cached content access. Preserve typed
  outcomes, including unknown, omitted and refused, across transports.
- Use isolated temporary state, deterministic inputs and faultable ports for
  tests of failure and recovery. Update protocol fixtures when an accepted
  contract change affects the wire representation.

## Checks

Run `just architecture-check` before and after editing the evidence engine.
For changes to delivery or accounting, review the [Holy Trinity Testing
models](docs/formal/dctx-evidence/README.md) and run `just trinity`.
Run `just evidence-check` for facade and CLI changes. Follow
[TESTING.md](docs/TESTING.md) for feature, integration and platform coverage.
Report the commands run and any gaps in verification. Keep local caches,
private data and machine-specific paths out of public changes.
