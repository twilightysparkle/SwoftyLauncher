#!/usr/bin/env bash
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
NEEDS="zig wine"
. "$(dirname "$SELF")/lib/env.sh"
OUT=${1:-$PWD/../build/directinput-observer-test}
mkdir -p "$OUT"
SH=../third_party/safetyhook
export ZIG_GLOBAL_CACHE_DIR=$PWD/../build/zig-cache ZIG_LOCAL_CACHE_DIR=$PWD/../build/zig-cache
zig cc -target x86_64-windows-gnu -O2 -I"$SH" -c "$SH/Zydis.c" -o "$OUT/Zydis.o"
zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness     -I../src -I../../packages/sdk/include -I"$SH" directinput_observer_test.cpp "$SH/safetyhook.cpp"     "$OUT/Zydis.o" -o "$OUT/directinput_observer_test.exe"
for case in shared fallback forwarding system; do
    WINEDEBUG=-all wine "$OUT/directinput_observer_test.exe" "$case"
done
