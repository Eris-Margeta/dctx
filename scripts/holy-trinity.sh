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
manifest="$repo/tools/testing-dependencies.json"
dependency() {
    python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]][sys.argv[3]])' "$manifest" "$1" "$2"
}
harness_rev=$(dependency holy-trinity revision)
bend_rev=$(dependency bend2 revision)
jar_hash=$(dependency tlc sha256)
[[ "$harness_rev" =~ ^[0-9a-f]{40}$ && "$bend_rev" =~ ^[0-9a-f]{40}$ && "$jar_hash" =~ ^[0-9a-f]{64}$ ]]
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
    [[ "$url" =~ ^https://github.com/[A-Za-z0-9.-]+/[A-Za-z0-9.-]+\.git$ ]]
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
prepare_source "$htt" "$(dependency holy-trinity repository)" "$harness_rev" packages/cli/src
GIT_NO_LAZY_FETCH=1 git -C "$htt" show "$harness_rev:packages/cli/package.json" |
    python3 -c 'import json,sys
expected = json.load(open(sys.argv[1]))["holy-trinity"]
actual = json.load(sys.stdin)
if actual["name"] != "holy-trinity" or any(actual[k] != expected[k] for k in ("version", "license")):
    sys.exit("Holy Trinity package does not match the declared dependency")
print("Verified holy-trinity", actual["version"], expected["revision"])' "$manifest"
prepare_source "$bend" "$(dependency bend2 repository)" "$bend_rev" bend2
if "$prepare" && [[ ! -e "$TLA2TOOLS_JAR" ]]; then
    curl --proto '=https' --proto-redir '=https' -fsSL --retry 2 -o "$work/tlc.jar" "$(dependency tlc url)"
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
export BEND_NO_TELEMETRY=1 DO_NOT_TRACK=1 TMPDIR="${DCTX_TRINITY_FIXTURE_TMPDIR:-$work}"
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
