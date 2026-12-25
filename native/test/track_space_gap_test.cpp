// Host-native unit test for the core's track space gap guard (native/src/core/guards/tracks/track_space_gap_logic.hpp).
// Built and run by native/test/run_tests.sh track_space_gap.

#include "core/guards/tracks/track_space_gap_logic.hpp"

#include <cstdio>

namespace gap = runtime::track_space_gap;

static int failed = 0;
static int asked = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static uint64_t nearest(uint64_t grid, uint64_t position)
{
    asked++;
    return grid == 0x2000 && position == 0x3000 ? 0x4000 : 0;
}

int main()
{
    expect(gap::volume_for(0x1000, 0x2000, 0x3000, nearest) == 0x1000, "the game's own volume is kept");
    expect(asked == 0, "a call with a volume looks nothing up");
    expect(gap::volume_for(0, 0x2000, 0x3000, nearest) == 0x4000, "a position in no volume takes the nearest one");
    expect(asked == 1, "the nearest volume is looked up once");
    expect(gap::volume_for(0, 0, 0x3000, nearest) == 0, "a system without a grid has no volume");
    expect(gap::volume_for(0, 0x2000, 0, nearest) == 0, "a call without a position has no volume");
    expect(asked == 1, "neither of them looks anything up");
    expect(gap::volume_for(0, 0x2001, 0x3000, nearest) == 0, "a grid with no volumes gives none");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
