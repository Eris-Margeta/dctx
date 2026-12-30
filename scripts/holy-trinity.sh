#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
# Run the official CLI against this checkout. Only --prepare fetches tool sources.
set -euo pipefail
cd "$(dirname "$0")/.."
repo="$PWD"
suite=docs/formal/dctx-evidence
htt="$repo/target/holy-trinity-testing"
bend="$repo/target/bend-tools/Bend-v2.0.40"
export TLA2TOOLS_JAR="$repo/target/dctx-tla2tools.jar"
readonly harness_rev=1cbb903e994a0270ff1692e81ae54a35c1005b30
readonly bend_rev=624dd9f4607cd29b0871a9b96d413bfb11e92f52
readonly jar_hash=936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88
prepare=false
case "${1:-}" in
    --prepare) prepare=true ;;
    "") ;;
    *) echo "usage: $0 [--prepare]" >&2; exit 2 ;;
esac
mkdir -p target
work=$(mktemp -d "$repo/target/holy-trinity.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
prepare_source() {
    local dir=$1 url=$2 revision=$3 path=$4
    if "$prepare" && [[ ! -e "$dir" ]]; then
        mkdir -p "$(dirname "$dir")"
        git init -q "$dir"
        git -C "$dir" remote add origin "$url"
        git -C "$dir" fetch --no-tags --depth=1 --filter=blob:none origin "$revision"
        git -C "$dir" sparse-checkout set "$path"
        git -C "$dir" checkout --detach "$revision"
    fi
    if [[ ! -d "$dir/.git" || $(git -C "$dir" rev-parse HEAD) != "$revision" ]]; then
        echo "Expected $revision in $dir. Run just trinity-prepare with empty tool paths." >&2
        exit 1
    fi
    # Export only pinned objects, independent of tool working tree edits.
    mkdir -p "$work/$path"
    GIT_NO_LAZY_FETCH=1 git -C "$dir" archive "$revision:$path" | tar -x -C "$work/$path"
}
prepare_source "$htt" https://github.com/Eris-Margeta/holy-trinity-testing.git "$harness_rev" packages/cli/src
prepare_source "$bend" https://github.com/HigherOrderCO/Bend.git "$bend_rev" bend2
if "$prepare" && [[ ! -e "$TLA2TOOLS_JAR" ]]; then
    curl -fsSL --retry 2 -o "$work/tlc.jar" https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar
    echo "$jar_hash  $work/tlc.jar" | shasum -a 256 -c -
    mv "$work/tlc.jar" "$TLA2TOOLS_JAR"
fi
echo "$jar_hash  $TLA2TOOLS_JAR" | shasum -a 256 -c -
if "$prepare"; then exit 0; fi
[[ "$(bun --version)" == 1.5.0 ]] || { echo "Bun 1.5.0 required" >&2; exit 1; }
lean --version | grep -F 'version 4.22.0,'
java -version 2>&1 | grep -E 'version "17[.]'
mkdir "$work/bin"
cat > "$work/bin/bend" <<'BEND'
#!/bin/sh
HOME="$TMPDIR" exec bun "$DCTX_BEND_MAIN" "$@"
BEND
chmod +x "$work/bin/bend"
export DCTX_BEND_MAIN="$work/bend2/main.ts" PATH="$work/bin:$PATH"
export BEND_NO_TELEMETRY=1 DO_NOT_TRACK=1 TMPDIR="$work"
export JAVA_TOOL_OPTIONS="-Xmx512m -XX:ActiveProcessorCount=2 -Djava.io.tmpdir=$work"
export CARGO_NET_OFFLINE=true
bun "$work/packages/cli/src/cli.ts" check --dir "$suite" --headers strict --pairs strict | tee "$work/gate.log"
grep -Fxq 'MODELS: headers: ok.' "$work/gate.log"
grep -Fxq '21 as expected, 0 failed, 0 skipped.' "$work/gate.log"

# Keep the existing cache publication model in the same gate. Run it in
# scratch space so TLC never writes traces beside checked-in sources.
cp -R docs/formal/dctx-cache "$work/cache"
TLC_WORKERS=1 sh "$work/cache/check.sh" | tee "$work/cache.log"
[[ "$(grep -c '^OK ' "$work/cache.log")" -eq 3 ]]
[[ "$(grep -c '^KILLED ' "$work/cache.log")" -eq 9 ]]
cargo test --locked --offline -p dctx-cli --test managed_evidence
