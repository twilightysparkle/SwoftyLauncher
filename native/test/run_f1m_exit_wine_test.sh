#!/usr/bin/env bash
# Builds native/test/f1m/exit_wine_test.cpp with native/f1m/core's exit record for Windows and ends it each way the
# record watches: the exit code is the one without the record, and the log has exactly one "exit: " line. A quit message on
# the game's thread also leaves one "exit begins: " line before it. Under Wine on Linux, natively on Windows (Git Bash).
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
OUT=${1:-$PWD/../build/f1m-exit-wine-test}
if [[ $NATIVE == 1 ]]; then
    RUN=()
else
    RUN=(wine)
    export WINEDEBUG=-all
fi
mkdir -p "$OUT"
set -e
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -I../third_party/safetyhook -c \
    ../third_party/safetyhook/safetyhook.cpp -o "$OUT/safetyhook.o"
"${PIN[@]}" zig cc -target x86_64-windows-gnu -O2 -I../third_party/safetyhook -c ../third_party/safetyhook/Zydis.c -o "$OUT/zydis.o"
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -Wall -Wextra -Werror -Wno-nullability-completeness \
    -fms-extensions -municode -I../f1m/common -I../f1m/core -isystem ../third_party/safetyhook -o "$OUT/exit_wine_test.exe" \
    f1m/exit_wine_test.cpp ../f1m/core/exit_record_win.cpp ../f1m/core/crash.cpp ../f1m/core/crash_win.cpp \
    "$OUT/safetyhook.o" "$OUT/zydis.o" -luser32
set +e
status=0
run() {
    local how=$1 want=$2 line=$3 log=$OUT/$1.log
    (cd "$OUT" && timeout 120 "${RUN[@]}" ./exit_wine_test.exe "$how.log" "$how")
    local code=$?
    if [[ $want == any && $code != 0 ]] || [[ $code == "$want" ]]; then
        echo "ok  : $how: exit code $code"
    else
        echo "FAIL: $how: exit code $code, wanted $want"
        status=1
    fi
    if [[ $(grep -c ' exit: ' "$log") == 1 ]] && grep -qE " exit: $line" "$log"; then
        echo "ok  : $how: one line"
    else
        echo "FAIL: $how: the log was:"
        cat "$log"
        status=1
    fi
}
run return 0 'normal quit, code 0 \(ExitProcess\), screen race_weekend, session_state 5'
run exit 5 'code 5 \(0x5\) by ExitProcess, screen race_weekend, session_state 5, from exit_wine_test\.exe\+0x'
run terminate 1 'code 1 \(0x1\) by TerminateProcess, screen race_weekend, session_state 5, from exit_wine_test\.exe\+0x'
run abort any 'abort\(\), screen race_weekend, session_state 5, from exit_wine_test\.exe\+0x'
# has <case> <pattern> and hasnt <case> <pattern>: what that case's log does and does not say
has() {
    if grep -qE -- "$2" "$OUT/$1.log"; then echo "ok  : $1: says $2"; else
        echo "FAIL: $1: nothing matches $2:"
        cat "$OUT/$1.log"
        status=1
    fi
}
hasnt() {
    if grep -qE -- "$2" "$OUT/$1.log"; then
        echo "FAIL: $1: says $2:"
        cat "$OUT/$1.log"
        status=1
    else
        echo "ok  : $1: does not say $2"
    fi
}
run raised 1 'code 1 \(0x1\) by TerminateProcess'
has raised 'this thread raised 0xe0000001 at [A-Za-z0-9_.]+\+0x[0-9a-f]+ [0-9]+ ms before'
has raised 'before it 0xc0000005 at exit_wine_test\.exe\+0x[0-9a-f]+ reading 0x0 '
run printed 1 'code 1 \(0x1\) by TerminateProcess'
has printed '0xe06d7363 at .* \(C\+\+ \.\?AVexception@std@@\) "no such thing in C:\\Users\\<user>\\file"'
has printed 'it printed "Assertion failed for <n> in C:\\Users\\<user>\\x\.cpp \(42\)"'
hasnt printed 'Some Body|76561198012345678'
run elsewhere 1 'code 1 \(0x1\) by TerminateProcess'
has elsewhere '; another thread [0-9]+ raised 0xe0000002 at [^ ]+ [0-9]+ ms before'
hasnt elsewhere 'this thread raised'
run old 1 'code 1 \(0x1\) by TerminateProcess'
hasnt old '0xe0000003'
run begins 7 'code 7 \(0x7\) by ExitProcess'
begins=$(grep -nE ' exit begins: the game posted its quit message \(7\), from the game\+0x[0-9a-f]+, screen race_weekend, exception record off$' \
    "$OUT/begins.log" | cut -d: -f1)
if [[ $begins == 1 && $(grep -c ' exit begins: ' "$OUT/begins.log") == 1 ]]; then
    echo "ok  : begins: one line, before the exit"
else
    echo "FAIL: begins: the log was:"
    cat "$OUT/begins.log"
    status=1
fi
run quit_raised 1 'code 1 \(0x1\) by TerminateProcess'
has quit_raised ' exit begins: .*, screen race_weekend, exception record off$'
has quit_raised 'this thread raised 0xe0000006'
hasnt quit_raised '0xe0000007'
run quit_elsewhere 1 'code 1 \(0x1\) by TerminateProcess'
hasnt quit_elsewhere 'exit begins|exception record off'
has quit_elsewhere 'this thread raised 0xe0000007'
run begins_elsewhere 7 'code 7 \(0x7\) by ExitProcess'
hasnt begins_elsewhere 'exit begins'
run begins_early 7 'code 7 \(0x7\) by ExitProcess'
hasnt begins_early 'exit begins'
hasnt exit 'exit begins'
(cd "$OUT" && SWOFTY_F1M_EXIT_RECORD=0 timeout 120 "${RUN[@]}" ./exit_wine_test.exe off.log off)
code=$?
if [[ $code == 5 ]] && ! grep -q ' exit: ' "$OUT/off.log"; then
    echo "ok  : SWOFTY_F1M_EXIT_RECORD=0: no hooks, no line"
else
    echo "FAIL: SWOFTY_F1M_EXIT_RECORD=0: exit code $code, the log was:"
    cat "$OUT/off.log"
    status=1
fi
[[ $status == 0 ]] && echo "f1m exit test: ALL PASSED" || echo "f1m exit test: FAILED"
exit $status
