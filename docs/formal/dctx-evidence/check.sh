#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
set -eu

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
runner="$here/../dctx-cache/tlc.sh"
export DCTX_EVIDENCE_JAVA="${DCTX_EVIDENCE_JAVA:-$(command -v java)}"
mkdir -p "$repo/target"
work=$(mktemp -d "$repo/target/dctx-evidence-tlc.XXXXXX")
mkdir -p "$work/bin" "$work/meta" "$work/model/expect-fail"
cp "$here/EvidenceLifecycle.tla" "$here/EvidenceLifecycle.cfg" "$work/model/"
cp "$here/expect-fail/"*.cfg "$work/model/expect-fail/"
# The shared runner supplies -Xmx2g. Override that argument before Java sees it.
cat > "$work/bin/java" <<'JAVA'
#!/usr/bin/env bash
set -eu
args=()
for arg in "$@"; do
    if [[ "$arg" == "-Xmx2g" ]]; then
        arg="-Xmx512m"
    fi
    args+=("$arg")
done
exec "$DCTX_EVIDENCE_JAVA" -Djava.io.tmpdir="$TMPDIR" -XX:ActiveProcessorCount=2 "${args[@]}"
JAVA
chmod +x "$work/bin/java"
export PATH="$work/bin:$PATH"
export TMPDIR="$work/meta"
export TLA2TOOLS_CACHE="$repo/target/dctx-tla2tools.jar"
export TLC_WORKERS=1
export TLC_TIMEOUT="${TLC_TIMEOUT:-90}"
echo "TLC outputs: $work"

check() {
    cfg=$1
    expected=$2
    name=$(basename "$cfg" .cfg)
    log="$work/$name.log"
    code=0
    sh "$runner" "$work/model/EvidenceLifecycle.tla" "$cfg" > "$log" 2>&1 || code=$?
    if [ "$code" -eq 124 ]; then
        echo "INCONCLUSIVE $name (timeout)"
    elif [ -z "$expected" ] && [ "$code" -eq 0 ] &&
         grep -Fq 'Model checking completed. No error has been found.' "$log"; then
        printf 'PASS %s\n' "$name"
        grep -F 'distinct states found' "$log" | tail -1
        return 0
    elif [ "$expected" = "EventuallyClean" ] && [ "$code" -eq 13 ] &&
         grep -Fxq 'PROPERTY EventuallyClean' "$cfg" &&
         grep -Fq 'Temporal properties were violated.' "$log" &&
         grep -Eq 'Back to state|Stuttering' "$log"; then
        printf 'KILLED %s (%s)\n' "$name" "$expected"
        return 0
    elif [ -n "$expected" ] && [ "$code" -eq 12 ] &&
         grep -Fq "Invariant $expected is violated." "$log" &&
         grep -Fq 'State 2:' "$log"; then
        printf 'KILLED %s (%s)\n' "$name" "$expected"
        return 0
    else
        printf 'FAIL %s (TLC exit %s)\n' "$name" "$code"
    fi
    tail -30 "$log"
    return 1
}

status=0
check "$work/model/EvidenceLifecycle.cfg" "" || status=1
for cfg in "$work/model/expect-fail/"*.cfg; do
    expected=$(sed -n 's/^\\\* EXPECT: \([A-Za-z0-9_]*\)$/\1/p' "$cfg")
    if [ -z "$expected" ]; then
        echo "Missing expected property: $cfg" >&2
        status=1
    else
        check "$cfg" "$expected" || status=1
    fi
done
exit "$status"
