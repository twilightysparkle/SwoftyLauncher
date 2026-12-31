#!/usr/bin/env bash
# Builds native/pit_wall.dll with zig, on Linux, macOS or Windows (Git Bash). SWOFTY_SDK_INCLUDE is the folder with
# swofty_f1m_api.h, swofty_f1m/ and swofty/; without it, an include/ folder here or the repository's.
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
if ! command -v zig >/dev/null; then
    exec nix shell nixpkgs#zig -c "$SELF" "$@"
fi
SDK=${SWOFTY_SDK_INCLUDE:-}
[ -n "$SDK" ] || { [ -d include ] && SDK=include; } || SDK=../../packages/sdk/include
export ZIG_GLOBAL_CACHE_DIR=$PWD/build/zig-cache ZIG_LOCAL_CACHE_DIR=$PWD/build/zig-cache
mkdir -p build native
zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -Wall -Wextra -Wno-nullability-completeness -I"$SDK" -shared -s \
    -o native/pit_wall.dll src/plugin.cpp
rm -f native/pit_wall.lib native/pit_wall.pdb
echo "built $PWD/native/pit_wall.dll"
