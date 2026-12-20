#!/usr/bin/env bash
# Builds native/test/f1m/guard_wine_test.cpp for Windows, as native/f1m/core/win.cpp is built, and runs it: under Wine on
# Linux, natively on Windows (Git Bash).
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
OUT=${1:-$PWD/../build/f1m-guard-wine-test}
if [[ $NATIVE == 1 ]]; then
    RUN=()
else
    RUN=(wine)
fi
mkdir -p "$OUT"
set -e
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -fms-extensions \
    -I../f1m/common -I../f1m/core -o "$OUT/guard_wine_test.exe" f1m/guard_wine_test.cpp ../f1m/core/crash.cpp ../f1m/core/crash_win.cpp
set +e
"${PIN[@]}" "${RUN[@]}" "$OUT/guard_wine_test.exe"
