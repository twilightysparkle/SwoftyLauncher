// Host-native unit test for the core's estimate lap time guard (native/src/core/guards/session/estimate_laptime_logic.hpp).
// Built and run by native/test/run_tests.sh estimate_laptime.

#include "core/guards/session/estimate_laptime_logic.hpp"
#include "core/guards/skips.hpp"
#include "core/guards/within.hpp"

#include <cstdint>
#include <cstdio>

namespace el = runtime::estimate_laptime;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    expect(el::tyre_ctx_missing(0), "a null tyre object is skipped");
    expect(!el::tyre_ctx_missing(0x1f4a3c8000), "a found tyre object runs the game's code");
    expect(!el::tyre_ctx_missing(1), "any non-null tyre object is kept");

    expect(el::unlap_count(2 - 5 + 2) == 0, "a car three laps past the suspension lap simulates none");
    expect(el::unlap_count(INT32_MIN) == 0, "the lowest count simulates none");
    expect(el::unlap_count(0) == 0, "a count of zero stays zero");
    expect(el::unlap_count(2) == 2, "a car on the suspension lap simulates its two laps");
    expect(el::unlap_count(78) == 78, "a car many laps down simulates all of them");
    expect(el::unlap_count(200) == 200, "a count as long as the history is kept");
    expect(el::unlap_count(201) == 200, "a count longer than the history is cut to it");
    expect(el::unlap_count(INT32_MAX) == 200, "the highest count is cut to the history");

    expect(el::history_lap(0) == 0 && el::history_lap(57) == 57, "a lap in the history is kept");
    expect(el::history_lap(199) == 199, "the last lap of the history is kept");
    expect(el::history_lap(200) == -1, "the first lap past the history has no recorded lap");
    expect(el::history_lap(32767) == -1, "the highest lap index has no recorded lap");
    expect(el::history_lap(-1) == -1, "the game's own index for no recorded lap is kept");

    using swofty_core::guards::Extent;
    using swofty_core::guards::within;
    constexpr uintptr_t FUNCTION = 0x142f68280, END = 0x142f69280;
    constexpr Extent WHOLE{FUNCTION, END};
    expect(within(0x142f68989, FUNCTION, WHOLE), "the count site inside its function is taken");
    expect(within(FUNCTION, FUNCTION, WHOLE) && within(END - 1, FUNCTION, WHOLE), "a function's first and last byte are inside");
    expect(!within(END, FUNCTION, WHOLE), "the byte after the function is outside");
    expect(!within(FUNCTION - 1, FUNCTION, WHOLE), "the byte before the function is outside");
    expect(!within(0x141000000, FUNCTION, WHOLE), "a match in other code is outside");
    expect(!within(0, FUNCTION, WHOLE), "a site that did not resolve is outside");
    expect(!within(0x142f68989, 0, WHOLE), "a function that did not resolve holds no site");
    expect(!within(0x142f68989, FUNCTION, {}), "a function with no .pdata entry holds no site");
    expect(!within(0x142f68989, FUNCTION, {FUNCTION - 0x40, END}), "an address in the middle of a function is not its start");

    swofty_core::guards::LogFirst<el::LOG_FIRST> s{"skips"};
    int lines = 0, last = 0;
    for (int i = 0; i < 500; i++) {
        auto line = s.note();
        if (line)
            lines++;
        if (line && *line.tail)
            last++;
    }
    expect(lines == el::LOG_FIRST, "five hundred skips produce exactly the capped number of lines");
    expect(last == 1, "the capped line is marked once");
    expect(s.count() == 500, "every skip is counted");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
