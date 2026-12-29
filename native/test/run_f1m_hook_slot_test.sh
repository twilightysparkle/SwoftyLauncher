#!/usr/bin/env bash
# Builds and runs native/test/f1m/hook_slot_test.cpp on the host, with safetyhook's Zydis. The target is named so zig builds
# for any x86_64 CPU: left to the host's, ccache hands one runner's object to a runner whose CPU lacks its instructions.
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
. "$(dirname "$SELF")/lib/env.sh"
export ZIG_GLOBAL_CACHE_DIR=$PWD/../build/zig-cache ZIG_LOCAL_CACHE_DIR=$PWD/../build/zig-cache
OUT=${1:-$PWD/../build/f1m-hook-slot-test}
ZYDIS=../third_party/safetyhook
mkdir -p "$OUT"
"${PIN[@]}" zig cc -target x86_64-linux-musl -O2 -I"$ZYDIS" -c "$ZYDIS/Zydis.c" -o "$OUT/zydis.o"
"${PIN[@]}" zig c++ -target x86_64-linux-musl -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -isystem "$ZYDIS" \
    -o "$OUT/hook_slot_test" f1m/hook_slot_test.cpp "$OUT/zydis.o"
"${PIN[@]}" "$OUT/hook_slot_test"
