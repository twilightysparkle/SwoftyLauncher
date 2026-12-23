// Host-native unit test for the core's slow load guard (native/src/core/guards/engine/slow_load_logic.hpp).
// Built and run by native/test/run_tests.sh slow_load.

#include "core/guards/engine/slow_load_logic.hpp"

#include <cstdio>

namespace sl = runtime::slow_load;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    constexpr uint32_t MAIN = 7, OTHER = 9;
    sl::StartupWaits waits;

    expect(!waits.second_wait(MAIN, 16000), "before the startup sequence a second wait keeps no limit");

    waits.begin(MAIN);
    expect(!waits.second_wait_over(MAIN, 1200), "no bounded wait, nothing to answer");

    auto limit = waits.second_wait(MAIN, 16000);
    expect(limit && *limit == sl::BUDGET_MS, "the first late job may take the whole budget");
    auto took = waits.second_wait_over(MAIN, 43000);
    expect(took && *took == 27000, "the time the second wait took");
    expect(!waits.second_wait_over(MAIN, 43000), "one second wait is answered once");

    limit = waits.second_wait(MAIN, 50000);
    expect(limit && *limit == sl::BUDGET_MS - 27000, "a later job gets what is left");
    waits.second_wait_over(MAIN, 50000 + *limit);
    limit = waits.second_wait(MAIN, 500000);
    expect(limit && *limit == 0, "a spent budget leaves nothing to wait");

    expect(!waits.second_wait(OTHER, 16000), "another thread keeps no limit");
    expect(!waits.second_wait_over(OTHER, 17000), "another thread is not answered");

    waits.end(OTHER);
    expect(waits.second_wait(MAIN, 16000).has_value(), "another thread does not end the sequence");
    waits.end(MAIN);
    expect(!waits.second_wait(MAIN, 16000), "after the startup sequence a second wait keeps no limit");

    waits.begin(MAIN);
    limit = waits.second_wait(MAIN, 16000);
    expect(limit && *limit == sl::BUDGET_MS, "a new sequence starts with the whole budget");

    if (failed)
        std::printf("%d failed\n", failed);
    return failed ? 1 : 0;
}
