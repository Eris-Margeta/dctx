#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
set -eu

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../.." && pwd)
checkout="$repo/target/bend-tools/Bend-v2.0.40"
pin=624dd9f4607cd29b0871a9b96d413bfb11e92f52
if [ "$#" -gt 0 ]; then
    echo "usage: BEND=/path/to/bend sh $0" >&2
    exit 2
fi
if [ -z "${BEND:-}" ]; then
    if [ ! -f "$checkout/bend2/main.ts" ] ||
       [ "$(git -C "$checkout" rev-parse HEAD)" != "$pin" ]; then
        echo "Bend checkout missing or unpinned; see $here/README.md" >&2
        exit 2
    fi
    set -- bun "$checkout/bend2/main.ts"
else
    set -- "$BEND"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export BEND_NO_TELEMETRY=1
export HOME="$work"
cd "$here"

if [ "$("$@" version)" != "bend 2.0.40" ]; then
    echo "expected Bend 2.0.40" >&2
    exit 2
fi
"$@" Evidence.bend >"$work/laws" 2>&1 || { cat "$work/laws" >&2; exit 1; }
grep -Fx 'ALL PROOFS CHECK' "$work/laws"

"$@" EvidenceTable.bend >"$work/predictions.txt"
diff -u predictions.txt "$work/predictions.txt"
echo 'Prediction table matches Bend 2 output'

sed -e 's/Bool.and(U32.is_eq(stage, 2), U32.is_eq(binding, 0))/U32.is_eq(stage, 2)/' \
    -e '/^import Base/i\
# Negative control: carry delivery into the new epoch.
' Evidence.bend >"$work/expected-broken"
diff -u "$work/expected-broken" EvidenceBroken.bend
if "$@" EvidenceBroken.bend >"$work/broken" 2>&1; then
    echo 'negative control unexpectedly passed' >&2
    exit 1
fi
grep -Fx 'SOME PROOFS FAIL' "$work/broken"
grep -Fx 'Location: fresh_epoch_loses_acked_bytes' "$work/broken"
