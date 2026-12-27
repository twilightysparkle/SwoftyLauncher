#!/usr/bin/env bash
# Builds refused_resize_windows_test.cpp and runs it on the WARP device. For Windows (Git Bash) only.
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
NEEDS=zig
. "$(dirname "$SELF")/lib/env.sh"
export ZIG_GLOBAL_CACHE_DIR=$PWD/../build/zig-cache ZIG_LOCAL_CACHE_DIR=$PWD/../build/zig-cache
OUT=${1:-$PWD/../build/refused-resize-test}
mkdir -p "$OUT"
zig c++ -target x86_64-windows-gnu -I../src -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -fms-extensions \
    refused_resize_windows_test.cpp -ld3d12 -ldxgi -luser32 -o "$OUT/refused_resize_test.exe"
timeout 120 "$OUT/refused_resize_test.exe"
