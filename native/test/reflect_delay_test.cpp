// Host-native unit test for the core's reflection delay guard (native/src/core/guards/engine/reflect_delay_logic.hpp).
// Built and run by native/test/run_tests.sh reflect_delay.

#include "core/guards/engine/reflect_delay_logic.hpp"

#include <cstdio>

namespace rd = runtime::reflect_delay;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    expect(rd::limit_frames(48000) == 1008000.0f, "the limit at 48 kHz");
    expect(!rd::too_far(19.9f * 48000, 48000), "the longest stock geometry can make is kept");
    expect(rd::too_far(1578220.0f, 48000), "the first crash's reflection is too far");
    expect(rd::too_far(1755709.0f, 48000), "so is the second's");
    expect(rd::extra_metres(1578220.0f, 48000, 345.0f) == 11343, "its extra path");
    expect(rd::extra_metres(1.0f, 0, 345.0f) == 0, "no sample rate, no length");

    rd::Dropped dropped;
    uint64_t times = 0;
    uint32_t metres = 0;
    expect(!dropped.take(times, metres), "nothing to report at first");
    dropped.note(11343);
    dropped.note(12600);
    dropped.note(8000);
    expect(dropped.take(times, metres) && times == 3 && metres == 12600, "the count and the longest");
    expect(!dropped.take(times, metres), "a session's count is reported once");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
