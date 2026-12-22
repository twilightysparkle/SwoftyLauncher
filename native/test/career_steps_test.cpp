// Host-native unit test for the core's career setup steps guard (native/src/core/guards/career/career_steps_logic.hpp).
// Built and run by native/test/run_tests.sh career_steps.

#include "core/guards/career/career_steps_logic.hpp"

#include <cstdio>

namespace cs = runtime::career_steps;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    const uint64_t begin = 0x345a80000, end = begin + 7 * 0xa0;
    expect(cs::rows(begin, end) == 7, "0x460 bytes are 7 rows");
    expect(cs::rows(begin, end + 0x9f) == 7, "part of a row is no row");
    expect(cs::rows(begin, begin) == 0 && cs::rows(end, begin) == 0 && cs::rows(0, 0) == 0, "an empty list has no rows");
    expect(!cs::past(0, begin, end), "the first row is filled");
    expect(!cs::past(6, begin, end), "the seventh row is filled");
    expect(cs::past(7, begin, end), "an eighth is past the screen's rows");
    expect(!cs::past(7, begin, end + 0xa0), "a screen with 8 rows takes the eighth");
    expect(cs::past(0, 0, 0), "a screen with no rows takes none");

    const uint8_t je[cs::BRANCH_BYTES] = {0x0f, 0x84, 0xa4, 0x01, 0x00, 0x00};
    expect(cs::branch_target(je, 0x141a2d4bf) == 0x141a2d663, "the je before the site leads to the next step's code");
    const uint8_t jne[cs::BRANCH_BYTES] = {0x0f, 0x85, 0xa4, 0x01, 0x00, 0x00};
    expect(cs::branch_target(jne, 0x141a2d4bf) == 0, "another branch gives no target");
    const uint8_t back[cs::BRANCH_BYTES] = {0x0f, 0x84, 0xf0, 0xff, 0xff, 0xff};
    expect(cs::branch_target(back, 0x141a2d4bf) == 0, "a branch backwards gives no target");

    const uint8_t steps[40] = {0x01, 0x05, 0x09, 0x0c, 0x0f, 0x0c, 0x0f, 0x0c};
    expect(cs::hex(steps, 8) == "01 05 09 0c 0f 0c 0f 0c", "the steps are listed in order");
    expect(cs::hex(steps, 0).empty(), "no steps list as nothing");
    expect(cs::hex(steps, 40).size() == 32 * 3 - 1 + 4, "a long list ends after 32 steps");

    cs::Setups setups;
    setups.filling(0x1000, 7, 8);
    expect(setups.warn(), "the first step past the rows warns");
    expect(!setups.warn(), "the next one in the same fill does not");
    setups.filling(0x1000, 0, 7);
    setups.filling(0x1000, 7, 9);
    expect(!setups.warn(), "a later fill of the same setup does not");
    setups.filling(0x1000, 0, 1);
    setups.filling(0x1000, 7, 8);
    expect(setups.warn(), "a setup started again warns again");
    setups.filling(0x2000, 7, 8);
    expect(setups.warn(), "another setup warns");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
