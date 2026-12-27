#!/usr/bin/env bash
# Builds native/test/f1m/stack_windows_test.cpp with native/f1m/core's handlers for Windows and fills a thread's stack: with
# the room reserve_stack keeps, the crash record names what filled it. Then another thread reads the pages the stack grows
# into: without the room three of them end the process with no fault recorded, with it sixteen do not. On Windows only (Git Bash).
set -uo pipefail
SELF=$(readlink -f "$0")
cd "$(dirname "$SELF")"
case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*) ;;
*)
    echo "this test needs Windows: Wine ends only the thread whose stack is full, and grows its stacks in its own way"
    exit 1
    ;;
esac
NEEDS=zig
. "$(dirname "$SELF")/lib/env.sh"
export ZIG_GLOBAL_CACHE_DIR=$PWD/../build/zig-cache ZIG_LOCAL_CACHE_DIR=$PWD/../build/zig-cache
OUT=${1:-$PWD/../build/f1m-stack-windows-test}
mkdir -p "$OUT"
set -e
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -I../third_party/safetyhook -c \
    ../third_party/safetyhook/safetyhook.cpp -o "$OUT/safetyhook.o"
"${PIN[@]}" zig cc -target x86_64-windows-gnu -O2 -I../third_party/safetyhook -c ../third_party/safetyhook/Zydis.c -o "$OUT/zydis.o"
"${PIN[@]}" zig c++ -target x86_64-windows-gnu -std=c++23 -O2 -Wall -Wextra -Werror -Wno-nullability-completeness \
    -Wno-infinite-recursion -fms-extensions -municode -I../f1m/common -I../f1m/core -isystem ../third_party/safetyhook \
    -o "$OUT/stack_windows_test.exe" f1m/stack_windows_test.cpp ../f1m/core/exit_record_win.cpp ../f1m/core/crash.cpp \
    ../f1m/core/crash_win.cpp "$OUT/safetyhook.o" "$OUT/zydis.o" -luser32
set +e
status=0
overflow() {
    rm -f "$OUT/$1.log" "$OUT/$1.log.flag"
    code=$(cd "$OUT" && timeout 120 ./stack_windows_test.exe "$1.log" "${2:-$1}" 2>/dev/null | tr -d '\r')
}
# Whole: a record cut off by the end of the stack does not count.
recorded() { grep -q 'EXCEPTION_STACK_OVERFLOW 0xc00000fd' "$OUT/$1.log" && grep -q '^end' "$OUT/$1.log"; }
expect() {
    if "${@:2}"; then echo "ok  : $1"; else
        echo "FAIL: $1:"
        cat "$OUT/65536.log"
        status=1
    fi
}
own() { [[ $(grep -c "^  stack_windows_test\.exe+0x" "$OUT/65536.log") -ge 26 ]]; }
used() { grep -qE '^stack in use: 11[0-9]{3} KB of 11[0-9]{3} KB' "$OUT/65536.log"; }
# The three functions of the test come once each at the thread's start, not only the one that repeats.
start() { [[ $(sed -n '/^stack in use/,/^end/p' "$OUT/65536.log" | grep "stack_windows_test\.exe+0x" | sort -u | wc -l) -ge 3 ]]; }
unflagged() { [[ -f $OUT/65536.log.flag && ! -s $OUT/65536.log.flag ]]; }
overflow 65536
expect "with 64 KB reserved the overflow is recorded" recorded 65536
ended() { [[ $code == "exit code 0xc0000"* ]]; }
expect "the process still ends on it ($code)" ended
expect "the record has the calls that repeat" own
expect "the record has how much of the stack was in use" used
expect "the record has how the thread got there" start
expect "the car look flag is left to the launcher" unflagged
# Without the reserve an overflow that is recorded at all is recorded as before: the flag marked, no outer part.
as_before() { ! recorded "$1" || { [[ -s $OUT/$1.log.flag ]] && ! grep -q '^stack in use' "$OUT/$1.log"; }; }
overflow 0
expect "without the reserve nothing of this is in the record" as_before 0
for room in 0 4096 16384; do
    overflow "$room"
    if recorded "$room"; then echo "seen: with $room bytes reserved: recorded ($code)"; else
        echo "seen: with $room bytes reserved: nothing recorded ($code)"
    fi
done
# guard <case> <bytes> <exit code>: a stack whose next pages another thread read.
guard() {
    overflow "$1" "$2"
    local lines=$(grep -c '^guard page: thread [0-9]* touched .* at stack_windows_test\.exe+0x' "$OUT/$1.log")
    local faults=$(grep -c '^exception: ' "$OUT/$1.log")
    if [[ $code == "exit code $3" && $lines == 1 && $faults == 0 ]]; then
        echo "ok  : $1: $code, who read the page is named, no fault reached the record"
    else
        echo "FAIL: $1: $code, wanted $3; $lines guard page lines, $faults faults:"
        cat "$OUT/$1.log"
        status=1
    fi
}
guard guard2-0 0 0x00000000
guard guard3-0 0 0xc0000005
guard guard3-64k 65536 0x00000000
guard guard16-64k 65536 0x00000000
guard guard17-64k 65536 0xc0000005
# Not asked for: the pages are used up as before, and nothing is written.
overflow unwatched-guard3-0 0
if [[ $code == "exit code 0xc0000005" ]] && ! grep -qE "^(guard page|exception): " "$OUT/unwatched-guard3-0.log"; then echo "ok  : without the lines nothing is recorded"; else
    echo "FAIL: without the lines: $code"
    cat "$OUT/unwatched-guard3-0.log"
    status=1
fi
for how in api outside bad asks; do
    overflow "$how-guard3-0" 0
    echo "seen: $how: $code, $(grep -c '^guard page: ' "$OUT/$how-guard3-0.log") guard page lines, pages:$(cat "$OUT/$how-guard3-0.log.pages")"
done
# elsewhere <case> <lines>: a guard page that is no stack, read by a thread that lives on.
elsewhere() {
    overflow "$1" 0
    local lines=$(grep -c "^guard page: thread [0-9]* touched one outside the game thread's stack" "$OUT/$1.log")
    if [[ $code == "exit code 0x00000000" && $lines == "$2" && $(grep -c '^exception: ' "$OUT/$1.log") == 0 && ! -s $OUT/$1.log.flag ]]; then
        echo "ok  : $1: $code, $lines guard page lines, no fault reached the record"
    else
        echo "FAIL: $1: $code, $lines guard page lines, wanted $2:"
        cat "$OUT/$1.log"
        status=1
    fi
}
elsewhere elsewhere 1
# The same read, but the scan for its line faults: no line, and the process lives.
elsewhere scanfault 0
[[ $status == 0 ]] && echo "f1m stack test: ALL PASSED" || echo "f1m stack test: FAILED"
exit $status
