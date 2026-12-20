#!/usr/bin/env bash
# Builds the F1 Manager 2024 loader's two proxies (native/f1m/loader/version.c, keplerapi.c) and a stand-in game folder
# (a host named F1Manager24.exe that imports KeplerAPI.dll, a stand-in for the game's DLL as KeplerAPI_real.dll, an
# arm.json the loader cannot arm from), and runs it under Wine on Linux, natively on Windows (Git Bash): the stand-in
# alone starts the loader and forwards the call, and with both proxies in the folder, whichever Windows loads first
# starts the loader and the other leaves it alone.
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
OUT=${1:-$PWD/../build/f1m-carrier-wine-test}
if [[ $NATIVE == 1 ]]; then
    RUN=()
else
    RUN=(wine)
fi
rm -rf "$OUT"
mkdir -p "$OUT/obj"
set -e
CC=(zig cc -target x86_64-windows-gnu -O2 -Wall -Wextra -Werror -D__USE_MINGW_ANSI_STDIO=1 -Wno-unused-parameter)
LOADER=(-I../src/loader -I../include -I../f1m/common)
"${PIN[@]}" "${CC[@]}" "${LOADER[@]}" -s -shared -o "$OUT/obj/version.dll" ../f1m/loader/version.c ../f1m/loader/version.def
"${PIN[@]}" "${CC[@]}" "${LOADER[@]}" -s -shared -o "$OUT/obj/KeplerAPI.dll" ../f1m/loader/keplerapi.c ../f1m/loader/keplerapi.def
"${PIN[@]}" "${CC[@]}" -shared -o "$OUT/obj/KeplerAPI_real.dll" f1m/carrier_real.c
"${PIN[@]}" "${CC[@]}" -o "$OUT/obj/F1Manager24.exe" f1m/carrier_host.c "$OUT/obj/keplerapi.lib"
"${PIN[@]}" "${CC[@]}" -DSTATIC_VERSION -o "$OUT/obj/F1Manager24-v.exe" f1m/carrier_host.c "$OUT/obj/version.lib" \
    "$OUT/obj/keplerapi.lib"
export WINEPREFIX="$OUT/prefix" WINEDLLOVERRIDES="version,KeplerAPI=n,b;mscoree,mshtml=;winemenubuilder.exe,winedbg.exe=d" WINEDEBUG=-all
mkdir -p "$WINEPREFIX"
log_path() {
    if [[ $NATIVE == 1 ]]; then
        echo "$(cygpath -u "$LOCALAPPDATA")/F1Manager24/Saved/Swofty/loader.log"
    else
        printf '%s\n' "$WINEPREFIX"/drive_c/users/*/AppData/Local/F1Manager24/Saved/Swofty/loader.log | head -1
    fi
}
set +e
status=0
check() {
    if grep -qE "$3" "$2"; then echo "ok  : $1"; else echo "FAIL: $1"; status=1; fi
}
count() {
    local n
    n=$(grep -cE "$3" "$2")
    if [[ $n == "$4" ]]; then echo "ok  : $1"; else echo "FAIL: $1 ($n lines)"; status=1; fi
}
scenario() {
    local name=$1 arg=$2
    shift 2
    local game=$OUT/$name
    mkdir -p "$game/swofty/native"
    echo '{}' > "$game/swofty/native/arm.json"
    cp "$OUT/obj/${HOST:-F1Manager24}.exe" "$game/F1Manager24.exe"
    cp "$OUT/obj/KeplerAPI_real.dll" "$game/"
    for f in "$@"; do cp "$OUT/obj/$f" "$game/"; done
    rm -f "$(log_path)"
    (cd "$game" && timeout 120 "${RUN[@]}" ./F1Manager24.exe $arg)
    local code=$?
    LOG=$(log_path)
    if [[ $code == 0 ]]; then echo "ok  : $name: the call reached the real DLL"; else echo "FAIL: $name: the host exited $code"; status=1; fi
}

echo "==== the stand-in alone"
scenario carrier "" KeplerAPI.dll
check "the stand-in starts the loader" "$LOG" 'loader \(KeplerAPI\.dll proxy\), pid'
check "it names the real DLL it forwards to" "$LOG" 'forwards: every export to .*KeplerAPI_real\.dll \(found\)'
check "it goes on to read arm.json" "$LOG" 'not armed: arm\.json'

echo "==== both proxies, the stand-in first"
scenario both-kepler-first version KeplerAPI.dll version.dll
count "one loader started" "$LOG" 'swofty std native loader \(' 1
check "it is the stand-in" "$LOG" 'loader \(KeplerAPI\.dll proxy\)'
count "arm.json was read once" "$LOG" 'not armed: arm\.json' 1

echo "==== both proxies, version.dll first"
HOST=F1Manager24-v scenario both-version-first "" KeplerAPI.dll version.dll
count "one loader started" "$LOG" 'swofty std native loader \(' 1
check "it is version.dll" "$LOG" 'loader \(version\.dll proxy\)'
count "arm.json was read once" "$LOG" 'not armed: arm\.json' 1

[[ $status == 0 ]] && echo "f1m carrier test: ALL PASSED" || echo "f1m carrier test: FAILED"
exit $status
