// Host-native unit test for the core's grid reveal team guard (native/src/core/guards/session/grid_reveal_logic.hpp).
// Built and run by native/test/run_tests.sh grid_reveal.

#include "core/guards/session/grid_reveal_logic.hpp"

#include <cstdio>

namespace gr = runtime::grid_reveal;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    expect(!gr::past_names(0), "the first team is lined up");
    expect(!gr::past_names(10), "the 11th team is lined up");
    expect(!gr::past_names(11), "the 12th team is lined up");
    expect(gr::past_names(12), "a 13th team has no name in the table");
    expect(gr::past_names(19), "a 20th team has none either");

    expect(gr::loop_exit(0x140342e33, 0x5c9) == 0x1403433fc, "the exit is the loop's own bound check target");
    expect(gr::loop_exit(0x140342e33, -0x33) == 0x140342e00, "a backwards target is read as signed");

    gr::Tally tally;
    expect(tally.first(), "the first cut is logged");
    expect(!tally.first(), "later ones are not");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
