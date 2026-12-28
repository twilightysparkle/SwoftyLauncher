#!/usr/bin/env bash
# Builds and runs native/test/f1m/hook_slot_test.cpp on the host, with safetyhook's Zydis.
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
. "$(dirname "$SELF")/lib/env.sh"
export ZIG_GLOBAL_CACHE_DIR=$PWD/../build/zig-cache ZIG_LOCAL_CACHE_DIR=$PWD/../build/zig-cache
OUT=${1:-$PWD/../build/f1m-hook-slot-test}
ZYDIS=../third_party/safetyhook
mkdir -p "$OUT"
"${PIN[@]}" zig cc -O2 -I"$ZYDIS" -c "$ZYDIS/Zydis.c" -o "$OUT/zydis.o"
"${PIN[@]}" zig c++ -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -isystem "$ZYDIS" \
    -o "$OUT/hook_slot_test" f1m/hook_slot_test.cpp "$OUT/zydis.o"
"${PIN[@]}" "$OUT/hook_slot_test"
