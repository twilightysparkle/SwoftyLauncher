#!/usr/bin/env bash
# Runs the F1 Manager 2024 core or live test ($2) built with address and undefined behaviour sanitizers by
# native/test/manifest.py into the folder given as $1, with the arguments after them: the part of the live test to run.
# A test goes on after an error, so one run tells them all, and fails if there was any. Run them as
# native/test/run_tests.sh f1m_san, which builds them first. A host compiler without the sanitizers skips them, except
# in CI, where that is a failure.
set -uo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")/.."
[ -n "${SWOFTY_TEST_GRAPH:-}" ] || exec test/run_tests.sh f1m_san
OUT=$1 name=f1m_$2_test_san
shift 2
export ASAN_OPTIONS=halt_on_error=0 UBSAN_OPTIONS=print_stacktrace=1
ERROR='ERROR: (Address|Leak)Sanitizer|: runtime error: '
if [ ! -x "$OUT/$name" ]; then
    echo "f1m_san: no host compiler with -fsanitize=address,undefined; skipped $name"
    [ -z "${CI:-}" ]
    exit
fi
"$OUT/$name" "$@" >"$OUT/$name.log" 2>&1
ended=$?
cat "$OUT/$name.log"
errors=$(grep -acE "$ERROR" "$OUT/$name.log")
if [ "$ended" -ne 0 ] || [ "$errors" -ne 0 ]; then
    echo "FAIL: $name $* ended with $ended and $errors sanitizer errors"
    grep -aE "$ERROR" "$OUT/$name.log" | sort | uniq -c | sort -rn | head -n 40
    exit 1
fi
