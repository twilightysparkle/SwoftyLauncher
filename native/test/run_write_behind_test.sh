#!/usr/bin/env bash
# Builds write_behind_test.cpp and the DLL it loads, and runs it: under Wine on Linux, natively on Windows (Git Bash).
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
OUT=${1:-$PWD/../build/write-behind-test}
SDK=../../packages/sdk/include
mkdir -p "$OUT"
if [[ $NATIVE == 1 ]]; then
    PIN=()
    RUN=()
else
    RUN=(wine)
    export WINEPREFIX=${WINEPREFIX:-$OUT/prefix} WINEDEBUG=-all
fi
CXX=(zig c++ -target x86_64-windows-gnu -I../src -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -I$SDK -I../include)
"${PIN[@]}" "${CXX[@]}" -shared -o "$OUT/write_behind_dll.dll" write_behind_dll.cpp || exit 1
"${PIN[@]}" "${CXX[@]}" -o "$OUT/write_behind_test.exe" write_behind_test.cpp || exit 1
[[ $NATIVE == 1 ]] || timeout 300 wineboot -i >/dev/null 2>&1
cd "$OUT"
timeout 300 "${PIN[@]}" "${RUN[@]}" "$OUT/write_behind_test.exe" 2>/dev/null
r=$?
[[ $r -eq 0 ]] || printf 'write_behind test: exit %d (0x%08x)\n' "$r" "$((r & 0xffffffff))"
exit $r
