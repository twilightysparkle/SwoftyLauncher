#!/usr/bin/env bash
# Runs the pattern scan test on the program native/test/manifest.py builds for it into the folder given as $1: with
# the KB build and Steam 1.0.145 (game_images.py) and a built native/dist/ it also checks every binding of each build's
# set against its exe, which it only reads; a binding the set marks unresolvable is named and not checked. Run it as native/test/run_tests.sh scan, which builds it first. It is a host test and takes no game lock.
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
[ -n "${SWOFTY_TEST_GRAPH:-}" ] || exec ./run_tests.sh scan
OUT=$1
IFS='|' read -r _ _ EXE < <(python3 -I game_images.py list kb)
IFS='|' read -r _ _ PORT < <(python3 -I game_images.py list steam-1.0.145)
CORE=$PWD/../dist/swofty/addons/core
BINDINGS=${SWOFTY_TEST_BINDINGS:-$CORE/bindings.json}
PORT_BINDINGS=$CORE/bindings.steam-26566308.json
missing=0
for f in "$EXE" "$BINDINGS" "$PORT" "$PORT_BINDINGS"; do
    [[ -f $f ]] || { missing=1; echo "scan_test: no $f"; }
done
if [[ $missing == 0 ]]; then
    "$OUT/scan_test" "$EXE" "$BINDINGS" "$PORT" "$PORT_BINDINGS"
    python3 -I game_images.py done 2 2
else
    echo "scan_test: the checks against the game exes are skipped"
    "$OUT/scan_test"
    python3 -I game_images.py done 0 2
fi
