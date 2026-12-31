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
# What a real overflow with nothing reserved gets: a whole record, the short lines, or nothing.
for case in 0 small; do
    overflow "$case" 0
    if grep -q 'too little stack' "$OUT/$case.log"; then
        echo "seen: overflow $case: short lines, $(grep -o 'stack left: [0-9]* bytes' "$OUT/$case.log")"
    elif grep -q '^exception: ' "$OUT/$case.log"; then
        echo "seen: overflow $case: a whole record"
    else
        echo "seen: overflow $case: nothing"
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
# The process ends with its own fault, not with one of the handlers', and the record has its line.
# ends <case> <bytes> <exit code> <line>
ends() {
    overflow "$1" "$2"
    if [[ $code == "exit code $3" ]] && grep -q "$4" "$OUT/$1.log" && grep -q '^end' "$OUT/$1.log"; then
        echo "ok  : $1: $code, the record has its line"
    else
        echo "FAIL: $1: $code, wanted $3 and '$4':"
        cat "$OUT/$1.log"
        status=1
    fi
}
# With nothing reserved, whether Windows can call any handler for an overflow is the processor's: with AMX it saves 11 KB of
# registers on that stack first, and ends the process with an access violation instead. Handlers that take nothing tell which.
overflow bare-small 0
if [[ $code == "exit code 0xc0000005" ]]; then
    echo "seen: Windows calls no handler for an overflow with nothing reserved here"
    overflow small 0
    if [[ $code == "exit code 0xc0000005" ]]; then
        echo "ok  : small: $code, as without the core's handlers"
    else
        echo "FAIL: small: $code, without the core's handlers 0xc0000005:"
        cat "$OUT/small.log"
        status=1
    fi
else
    ends small 0 0xc00000fd 'EXCEPTION_STACK_OVERFLOW 0xc00000fd'
fi
ends inner 0 0xc0000005 'EXCEPTION_ACCESS_VIOLATION 0xc0000005 reading 0x0'
# A handler left next to no stack writes nothing; one left a little writes a short line; neither stays busy after it.
overflow spent40 40
if [[ $code == "exit code 0x00000000" && $(grep -c '^exception: ' "$OUT/spent40.log") == 1 ]] && ! grep -q 'too little stack' "$OUT/spent40.log"; then
    echo "ok  : spent40: $code, only the fault with stack is recorded"
else
    echo "FAIL: spent40: $code:"
    cat "$OUT/spent40.log"
    status=1
fi
overflow spent4096 4096
if [[ $code == "exit code 0x00000000" && $(grep -c '^exception: ' "$OUT/spent4096.log") == 2 ]] && grep -q 'stack left: [0-9]* bytes' "$OUT/spent4096.log"; then
    echo "ok  : spent4096: $code, a short line and then a whole record"
else
    echo "FAIL: spent4096: $code:"
    cat "$OUT/spent4096.log"
    status=1
fi
# At every depth, down to the end of the stack, a handled fault survived with handlers that take nothing is survived with
# the core's. All three of their tiers have to be among the depths.
survived=0 whole=0 short=0 none=0 lost=()
for ((left = 256; left <= 24576; left += 256)); do
    overflow bare-left "$left"
    [[ $code == "exit code 0x00000000" ]] || continue
    survived=$((survived + 1))
    overflow core-left "$left"
    [[ $code == "exit code 0x00000000" ]] || lost+=("$left:$code")
    if grep -q 'too little stack' "$OUT/core-left.log"; then
        short=$((short + 1))
    elif grep -q '^exception: ' "$OUT/core-left.log"; then
        whole=$((whole + 1))
    else
        none=$((none + 1))
    fi
done
echo "seen: survived without the core's handlers at $survived depths; with them $whole whole records, $short short, $none none"
if [[ $whole -gt 0 && $short -gt 0 && ${#lost[@]} == 0 ]]; then
    echo "ok  : a handled fault is survived at all $survived depths it is survived at without the core's handlers"
else
    echo "FAIL: of $survived depths survived without the core's handlers, lost with them (bytes left:exit): ${lost[*]}"
    status=1
fi
[[ $status == 0 ]] && echo "f1m stack test: ALL PASSED" || echo "f1m stack test: FAILED"
exit $status
