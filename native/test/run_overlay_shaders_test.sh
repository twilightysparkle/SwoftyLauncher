#!/usr/bin/env bash
# Builds overlay_shaders_windows_test.cpp and compares the overlay's shipped shaders with what Microsoft's compiler makes of
# their text. For Windows (Git Bash) only: Wine's d3dcompiler_47.dll is another compiler.
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
NEEDS=zig
. "$(dirname "$SELF")/lib/env.sh"
export ZIG_GLOBAL_CACHE_DIR=$PWD/../build/zig-cache ZIG_LOCAL_CACHE_DIR=$PWD/../build/zig-cache
OUT=${1:-$PWD/../build/overlay-shaders-test}
mkdir -p "$OUT"
zig c++ -target x86_64-windows-gnu -I../src -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -fms-extensions \
    overlay_shaders_windows_test.cpp -o "$OUT/overlay_shaders_test.exe"
cd "$OUT"
timeout 120 ./overlay_shaders_test.exe shader_code.hpp
