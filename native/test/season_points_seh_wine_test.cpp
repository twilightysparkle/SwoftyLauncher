// The restore of a finished season's points rebuild as the core has it (season_points_seh.cpp), under Wine: the preset
// goes back when the rebuild returns, throws, or raises an exception the way the game's own code would.
// native/test/run_tests.sh season_points_restore builds and runs it.

#include "core/boxes/picker/season_points_logic.hpp"

#include <windows.h>

#include <cstdint>
#include <cstdio>

namespace sp = era_picker::season_points;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static uint64_t preset = 100, seen = 0;
static sp::Swaps held;

static void counts(void *) { seen = preset; }

static void throws(void *)
{
    seen = preset;
    throw 1;
}

static void raises(void *)
{
    seen = preset;
    RaiseException(0xE06D7363, 0, 0, nullptr);
}

static void restore(void *) { held.restore(); }

static void swapped(sp::Call call)
{
    seen = 0;
    held.swap(&preset, 7);
    sp::restoring(call, nullptr, restore, nullptr);
}

static bool caught_raise()
{
    __try {
        swapped(raises);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return true;
    }
    return false;
}

static bool caught_throw()
{
    try {
        swapped(throws);
    } catch (int) {
        return true;
    }
    return false;
}

int main()
{
    swapped(counts);
    expect(seen == 7 && preset == 100, "the preset is in for the rebuild and goes back after it");
    expect(caught_throw() && seen == 7 && preset == 100, "it goes back when the rebuild throws");
    expect(caught_raise() && seen == 7 && preset == 100, "it goes back when the rebuild raises an exception");
    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
