#!/usr/bin/env bash
# Checks the archive manifest.json's "erp" names offline with tools/track_check.py: collision tile names and order,
# TrackSpace and TSQuadTree, AI corner spans and brake lines, track limits, spawns and pit release. Run it after
# track/standin.sh or after each rebuild of your archive; it exits 1 when a check FAILs.
#   track/check.sh                      the archive alone
#   track/check.sh --ref <stock.erp>    also compare with the base track's archive
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
NAME=$(sed -n 's/.*"erp": *"\([^"]*\)".*/\1/p' manifest.json)
[ -f "$NAME" ] || { echo "track/check.sh: no track/$NAME yet; run track/standin.sh first" >&2; exit 2; }
TOOL=${SWOFTY_TOOLS:-$(readlink -f ../../../../tools)}/track_check.py
PY=${PYTHON:-}
if [ -z "$PY" ]; then
    for c in python3 python py; do
        "$c" -c '' 2>/dev/null && { PY=$c; break; }
    done
fi
[ -n "$PY" ] || { echo "track/check.sh: no Python 3 found; set PYTHON" >&2; exit 2; }
exec "$PY" "$TOOL" "$NAME" "$@"
