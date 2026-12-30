<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Releasing dctx

Maintainer runbook for `.github/workflows/release.yml` and the website build.
Desktop keeps its separate `release-desktop.yml`, which only accepts manual dispatch
on a `desktop-v*` tag. The [publication gate](../RELEASING.md#publication-gate) applies.
CLI publication starts when a maintainer pushes a `v*` tag or dispatches the release
workflow on that tag.

1. **Prepare:** set stable `X.Y.Z` in `VERSION`; run `tools/sync-version.sh --write`
   and `--check`. This updates crate versions and exact registry requirements,
   Cargo.lock, the optional host's local dependency pins and lockfile, project
   metadata and the README badge, plus the Python wrapper version
   (`packages/python/pyproject.toml` version and `dctx-binary-*` pins,
   `src/dctx/_version.py`); the Go `Version` const (it reruns `go generate ./...` in
   `packages/go`, so install Go first; without Go only the const line is rewritten);
   and the `vX.Y.Z` release links, tag pins and install commands in README.md,
   `docs/{MODALITIES,START,VERIFYING,README}.md` and the Go and Python package
   READMEs; and the committed npm manifests under `packaging/npm/*/package.json`
   (the npm client requires the engine version to equal its package version, so the
   npm parity tests need them in step). At release time `tools/release/prepare-npm.py`
   rewrites copies of them from the tag. `sync-version.sh` also updates the RPC `hello` example in
   `docs/protocol/README.md` and the version, tag and links in the website facts
   (`tools/website/data/facts.json`); set its `released` date to the changelog date.
   Desktop versions remain separate. Then regenerate the website (`just site`) so
   its copies of those docs follow. Move completed changes into a dated
   `## [X.Y.Z]` section in root `CHANGELOG.md`.
2. **Validate:** run `scripts/release-check.sh --preflight-only`, the full relevant
   [CI and platform checks](TESTING.md), `cargo package --list -p dctx-cli`, and
   `tools/release/publish-crates.sh --dry-run --allow-dirty`. First-release dry runs
   of dependent crates need their dependencies already indexed on crates.io; use
   `--offline` locally to diagnose cached availability. Dev-only path dependencies
   intentionally have no registry version and Cargo omits them from published manifests,
   avoiding dev dependency publication cycles. There are 36 public crates, including
   the bundled `dctx-plugin-git`; both desktop packages have `publish = false`.
   The Linux release smoke check requires a working `strace` and `timeout`. Record
   its network result separately when preparing from macOS.
3. **Tag:** after the [publication gate](../RELEASING.md#publication-gate), record
   owner authorization for the exact release commit. The commit must have passed
   full main-push CI. Create `git tag -a "v$(cat VERSION)" -m "dctx $(cat VERSION)"`
   at that commit, then run
   `git push origin "v$(cat VERSION)"`. Never move an existing published tag.
4. **Observe:** preflight validates the tag, verifies the release metadata and notes,
   and checks full CI. Later jobs use the verified commit SHA. Four native builds use the Rust pin in
   `tools/release/toolchain.env` and `tools/release/build.sh` to produce Linux
   x64/ARM64 **musl** and macOS x64/ARM64 archives, plus target-specific
   CycloneDX JSON SBOMs (`cargo-cyclonedx` 0.5.10, Cargo metadata, default CLI features).
   Each native archive contains `dctx`, LICENSE and NOTICE.
   Two additional fresh-runner Linux x86_64 musl builds must produce identical
   SHA-256 digests and bytes before signing. This gate can also be run manually via
   `reproducible.yml` without publishing. See [verification and reproducibility](VERIFYING.md).
   The `sign` job alone has `id-token: write` and `attestations: write`. It uses
   GitHub OIDC with cosign 3.1.4, signs all archives/SBOMs/checksums/provenance
   envelopes and emits a `.sigstore.json` bundle per payload. It creates and signs
   per-platform air-gap tarballs, with directly installable binaries, internal
   signed manifests and verification evidence, and attests every native and air-gap
   archive using GitHub artifact attestations. Only `release` has `contents: write`;
   it publishes the sealed assets with the changelog notes. For a manual release
   dispatch, select the release tag as the workflow ref **and** supply that tag as
   the input (`gh workflow run release.yml --ref vX.Y.Z -f tag=vX.Y.Z`); preflight
   rejects a different ref so certificate identities always bind the release tag.
   The owner publishes npm packages from separately verified GitHub release assets,
   issuing the four platform packages before the shim. The npm and Python workflows
   build and test candidate packages. The `crates-publish` job runs when its optional
   token is configured. It publishes in dependency order and Cargo waits for indexing.
   Smoke-check each authorized registry publication using the exact new version.
5. **Website:** regenerate `website/` with `just site` alongside source changes
   and update `tools/website/data/dates.json` with `build.py --refresh-dates` after
   doc commits. Normal CI checks CLI capture. The `deploy-site.yml` workflow builds
   changed inputs with the pinned Python dependencies, runs
   `check.py --working-tree --no-capture` and stores a short-lived artifact. It is
   available through manual dispatch or a workflow call. Deployment of site bytes
   requires separate owner authorization.

For authorized crates.io publication, the optional `CARGO_REGISTRY_TOKEN`
repository secret needs permission to create or publish each crate listed by
`tools/release/publish-crates.sh --list`.

`GITHUB_TOKEN` is supplied automatically. Only the signing job gets OIDC access;
keyless signing needs no stored signing key. The cosign bootstrap is pinned by
version and the GitHub API release-asset SHA-256 in `tools/release/install-cosign.sh`. The repository must permit GitHub
artifact attestations. Enable GitHub private vulnerability reporting as described
in [SECURITY.md](../SECURITY.md). Keep registry tokens outside Git.

The quality job runs pinned `cargo-audit` 0.22.2 against Cargo.lock alongside the
existing cargo-deny licence policy. `.cargo/audit.toml` contains the committed
advisory ignore list, initially empty. An exception requires an advisory ID,
affected dependency path, reason and expiry; do not add ignores merely to make
CI green. Audit needs current RustSec advisory data and fails if it cannot fetch
it. Workflow lint uses actionlint v1.7.7 at its API-resolved commit; only the known
`macos-15-intel` runner-label warning is ignored. Run
`bash tools/release/lint-workflows.sh` and
`python3 -m unittest discover -s tools/release -p 'test_supply_chain.py' -v` locally.
All third-party action references are full commit SHAs resolved through the GitHub
commits API. Update pins deliberately and validate workflows after each update.

**Rollback:** stop CLI publication by disabling the release workflow. Revert a bad
website source change on main and regenerate the site for an authorized rollout.
For a bad CLI release, mark the GitHub Release prerelease/remove
its assets, deprecate affected npm versions and point `latest` to a known-good version;
yank affected crate versions (`cargo yank --version X.Y.Z CRATE`), then ship a new
patch version. Published versions cannot be overwritten. After a partial publish,
finish only the missing versions in dependency/platform-first order from the original
reviewed tag; do not rerun already successful immutable uploads blindly.
