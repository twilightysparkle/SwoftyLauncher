#!/usr/bin/env bash
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
if ! command -v zig >/dev/null; then
    exec nix shell nixpkgs#zig -c "$SELF" "$@"
fi
# Use Zig's shared cache so installing the addon folder does not copy a compiler cache.
zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -Wall -Wextra -Iinclude -shared -s \
    -o sample_plugin.dll src/sample_plugin.cpp
rm -f sample_plugin.lib
echo "built $(pwd)/sample_plugin.dll"
