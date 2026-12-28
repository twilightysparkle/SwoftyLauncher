#!/usr/bin/env bash
# Builds native/test/f1m/hook_slot_wine_test.cpp for Windows, with safetyhook as native/f1m/build.sh builds it, and runs
# it: under Wine on Linux, natively on Windows (Git Bash).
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
OUT=${1:-$PWD/../build/f1m-hook-slot-wine-test}
if [[ $NATIVE == 1 ]]; then
    RUN=()
else
    RUN=(wine)
fi
mkdir -p "$OUT"
set -e
SAFETYHOOK=../third_party/safetyhook
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -I"$SAFETYHOOK" -c "$SAFETYHOOK/safetyhook.cpp" -o "$OUT/safetyhook.o"
"${PIN[@]}" zig cc -target x86_64-windows-gnu -O2 -I"$SAFETYHOOK" -c "$SAFETYHOOK/Zydis.c" -o "$OUT/zydis.o"
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -fms-extensions \
    -I../f1m/core -isystem "$SAFETYHOOK" -o "$OUT/hook_slot_wine_test.exe" f1m/hook_slot_wine_test.cpp "$OUT/safetyhook.o" \
    "$OUT/zydis.o"
set +e
"${PIN[@]}" "${RUN[@]}" "$OUT/hook_slot_wine_test.exe"
