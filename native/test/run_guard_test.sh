#!/usr/bin/env bash
# Builds src/core/hooks/guard.cpp, src/core/diagnostics/session_freeze_step.cpp and
# src/core/render/d3d12/window_wait_leave.cpp as native/build.sh does and runs each guard_test.cpp case in its own process: under Wine on Linux, natively on Windows (Git Bash). Install: guard_test.cpp -> native/test/hooks/,
# this script -> native/test/.
set -uo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*) NATIVE=1 ;;
*) NATIVE=0 ;;
esac
NEEDS=zig
[[ $NATIVE == 0 ]] && NEEDS="zig wine"
. "$(dirname "$SELF")/lib/env.sh"
export ZIG_GLOBAL_CACHE_DIR=$PWD/../build/zig-cache ZIG_LOCAL_CACHE_DIR=$PWD/../build/zig-cache
OUT=${1:-$PWD/../build/guard-test}
if [[ $NATIVE == 1 ]]; then
    PIN=()
    RUN=()
else
    RUN=(wine)
fi
SDK=../../packages/sdk/include
mkdir -p "$OUT"
set -e
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -I../src -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -fms-extensions \
    -I$SDK -c ../src/core/hooks/guard.cpp -o "$OUT/hooks_guard.o" 2>/dev/null
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -I../src -std=c++23 -O2 -Wall -Wextra -fms-extensions \
    -c ../src/core/diagnostics/session_freeze_step.cpp -o "$OUT/session_freeze_step.o"
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -I../src -std=c++23 -O2 -Wall -Wextra -fms-extensions \
    -c ../src/core/render/d3d12/window_wait_leave.cpp -o "$OUT/window_wait_leave.o"
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -I../src -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -fms-extensions \
    -Wno-missing-designated-field-initializers -I$SDK -o "$OUT/guard_test.exe" hooks/guard_test.cpp "$OUT/hooks_guard.o" \
    "$OUT/session_freeze_step.o" "$OUT/window_wait_leave.o"
set +e
if [[ $NATIVE == 0 ]]; then
    export WINEPREFIX=${WINEPREFIX:-$OUT/prefix} WINEDEBUG=-all
    timeout 300 wineboot -i >/dev/null 2>&1
fi
status=0
for c in fine av_plain av_locals throw_plain throw_locals msvc_code sdk_av sdk_throw sdk_service_throw sdk_blamed blamed copy_fault copy_fault_sizes copy_fault_ranges copy_fault_real copy_unwind step_fine step_av step_throw leave_fine leave_av leave_throw; do
    out=$(timeout 120 "${PIN[@]}" "${RUN[@]}" "$OUT/guard_test.exe" "$c" 2>/dev/null)
    r=$?
    echo "$out"
    if [[ $r -ne 0 ]]; then
        grep -q "^ok  \|^FAIL" <<<"$out" || printf 'FAIL: %s: the process died (exit %d, 0x%08x) before reporting\n' "$c" "$r" "$((r & 0xffffffff))"
        status=1
    fi
done
echo "guard test: $([[ $status -eq 0 ]] && echo passed || echo FAILED)"
exit $status
