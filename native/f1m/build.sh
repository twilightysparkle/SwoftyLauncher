#!/usr/bin/env bash
# Builds Swofty Std native for F1 Manager 2024 with zig: the loader (version.dll, the forwarding proxy, and carrier/
# KeplerAPI.dll, its stand-in for the game's own DLL) and the core (swofty_std.dll, with F1 25's safetyhook for its
# hooks). Objects go to native/build/f1m; the files the launcher places go to native/dist-f1m, laid out as in the
# game's Binaries\Win64 folder: version.dll and swofty/native/swofty_std.dll, and carrier/KeplerAPI.dll for a copy where
# Windows never loads version.dll from there.
set -euo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")/.."

if ! command -v zig >/dev/null; then
    exec nix shell nixpkgs#zig -c "$SELF" "$@"
fi
export ZIG_GLOBAL_CACHE_DIR=${ZIG_GLOBAL_CACHE_DIR:-$PWD/build/zig-cache} ZIG_LOCAL_CACHE_DIR=${ZIG_LOCAL_CACHE_DIR:-$PWD/build/zig-cache}
. tools/pin.sh

OUT=build/f1m
DIST=dist-f1m
SDK=../packages/sdk/include
TARGET=x86_64-windows-gnu
mkdir -p "$OUT/obj" "$OUT/gen"
rm -rf "$DIST"
mkdir -p "$DIST/swofty/native" "$DIST/carrier"

python3 f1m/tools/sites.py f1m/re/db "$OUT/gen/sites.h" "$OUT/gen/loader_rows.h"
if ! cmp -s "$OUT/gen/sites.h" f1m/core/sites.h || ! cmp -s "$OUT/gen/loader_rows.h" f1m/common/loader_rows.h; then
    echo "build.sh: native/f1m/core/sites.h or native/f1m/common/loader_rows.h is not what native/f1m/re/db makes; run" \
        "python3 native/f1m/tools/sites.py native/f1m/re/db native/f1m/core/sites.h native/f1m/common/loader_rows.h" >&2
    exit 1
fi

python3 f1m/tools/support.py f1m/re/db "$OUT/gen/build_table.rs"
if ! cmp -s "$OUT/gen/build_table.rs" ../packages/core/src/games/f1_manager_24/build_table.rs; then
    echo "build.sh: packages/core/src/games/f1_manager_24/build_table.rs is not what native/f1m/re/db makes; run" \
        "python3 native/f1m/tools/support.py native/f1m/re/db packages/core/src/games/f1_manager_24/build_table.rs" >&2
    exit 1
fi

"${PIN[@]}" zig cc -target "$TARGET" -O2 -Wall -Wextra -Werror -D__USE_MINGW_ANSI_STDIO=1 -s -shared -Isrc/loader -Iinclude \
    -If1m/common -o "$OUT/version.dll" f1m/loader/version.c f1m/loader/version.def
"${PIN[@]}" zig cc -target "$TARGET" -O2 -Wall -Wextra -Werror -D__USE_MINGW_ANSI_STDIO=1 -s -shared -Isrc/loader -Iinclude \
    -If1m/common -o "$OUT/KeplerAPI.dll" f1m/loader/keplerapi.c f1m/loader/keplerapi.def
CXXFLAGS=(-target "$TARGET" -std=c++23 -O2 -Wall -Wextra -Werror -Wno-nullability-completeness -fms-extensions
    -I"$SDK" -If1m/common -If1m/core -Isrc/loader -Iinclude -isystem third_party/safetyhook)
OBJS=()
for src in f1m/core/*.cpp; do
    obj=$OUT/obj/$(basename "${src%.cpp}").o
    "${PIN[@]}" zig c++ "${CXXFLAGS[@]}" -c "$src" -o "$obj"
    OBJS+=("$obj")
done
"${PIN[@]}" zig c++ -target "$TARGET" -std=c++23 -O2 -Ithird_party/safetyhook -c third_party/safetyhook/safetyhook.cpp \
    -o "$OUT/obj/safetyhook.o"
"${PIN[@]}" zig cc -target "$TARGET" -O2 -Ithird_party/safetyhook -c third_party/safetyhook/Zydis.c -o "$OUT/obj/zydis.o"
OBJS+=("$OUT/obj/safetyhook.o" "$OUT/obj/zydis.o")
"${PIN[@]}" zig c++ -target "$TARGET" -shared -s -o "$OUT/swofty_std.dll" "${OBJS[@]}" -lws2_32

cp "$OUT/version.dll" "$DIST/version.dll"
cp "$OUT/KeplerAPI.dll" "$DIST/carrier/KeplerAPI.dll"
cp "$OUT/swofty_std.dll" "$DIST/swofty/native/swofty_std.dll"
python3 tools/unwind_check.py "$DIST/swofty/native/swofty_std.dll" SwoftyF1mGuardedCopy
for f in "$DIST/version.dll" "$DIST/carrier/KeplerAPI.dll" "$DIST/swofty/native/swofty_std.dll"; do
    echo "== $f"
    if command -v objdump >/dev/null; then
        objdump -p "$f" | grep -E 'DLL Name' || true
    fi
    sha256sum "$f"
done
