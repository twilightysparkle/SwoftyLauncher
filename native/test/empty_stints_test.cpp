// Host-native unit test for the core's empty stint list guard (native/src/core/guards/session/empty_stints_logic.hpp).
// Built and run by native/test/run_tests.sh empty_stints.

#include "core/guards/session/empty_stints_logic.hpp"

#include <cstdio>
#include <cstring>

namespace es = runtime::empty_stints;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    alignas(8) uint8_t strategy[0x100] = {};
    auto vector = [&](uint64_t begin, uint64_t end) {
        std::memcpy(strategy + es::WORKING_BEGIN, &begin, sizeof begin);
        std::memcpy(strategy + es::WORKING_END, &end, sizeof end);
    };

    expect(es::no_stints(strategy), "a list that was never allocated is empty");
    vector(0x30d1eca0, 0x30d1eca0);
    expect(es::no_stints(strategy), "a cleared list is empty");
    vector(0x30d1eca0, 0x30d1ecd8);
    expect(!es::no_stints(strategy), "a car with one stint runs the game's code");
    expect(!es::no_stints(nullptr), "no strategy is left to the game");

    strategy[es::CAR_INDEX] = 10;
    expect(es::car_of(strategy) == 10, "the car index is read at +0xc4");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
