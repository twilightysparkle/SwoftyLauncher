#!/usr/bin/env bash
# Builds window_wait_windows_test.cpp and runs it in both modes. For Windows (Git Bash) only.
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
NEEDS=zig
. "$(dirname "$SELF")/lib/env.sh"
export ZIG_GLOBAL_CACHE_DIR=$PWD/../build/zig-cache ZIG_LOCAL_CACHE_DIR=$PWD/../build/zig-cache
OUT=${1:-$PWD/../build/window-wait-test}
SDK=../../packages/sdk/include
mkdir -p "$OUT"
zig c++ -target x86_64-windows-gnu -I../src -I../include -I$SDK -std=c++23 -O2 -Wall -Wextra -DSWOFTY_MEM_SHARED \
    window_wait_windows_test.cpp ../src/core/runtime/mem_pages.cpp -luser32 -o "$OUT/window_wait_test.exe"
timeout 60 "$OUT/window_wait_test.exe"
timeout 60 "$OUT/window_wait_test.exe" named
