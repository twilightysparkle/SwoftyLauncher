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
    expect(!gr::past_lineup(10, 11), "an 11-team career lines up its 11th team");
    expect(!gr::past_lineup(11, 12), "a 12-team career lines up its 12th team");
    expect(!gr::past_lineup(9, 10), "a 10-team career lines up its 10th team");
    expect(!gr::past_lineup(0, 13), "a 13-team career lines up its first team");
    expect(!gr::past_lineup(9, 13), "and its 10th");
    expect(gr::past_lineup(10, 13), "but not an 11th, which the 10-team layout would fill with a team already shown");
    expect(gr::past_lineup(12, 13), "nor a 13th, which has no name in the table");
    expect(gr::past_lineup(10, 20), "a 20-team career stops at the same place");

    expect(gr::loop_exit(0x140342e33, 0x5c9) == 0x1403433fc, "the exit is the loop's own bound check target");
    expect(gr::loop_exit(0x140342e33, -0x33) == 0x140342e00, "a backwards target is read as signed");

    gr::Tally tally;
    expect(tally.first(), "the first cut is logged");
    expect(!tally.first(), "later ones are not");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
