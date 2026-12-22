// Host-native unit test for the stall report's critical section owners (native/src/core/diagnostics/crash/stall_locks_logic.hpp).
// Built and run by native/test/run_tests.sh stall_locks.

#include "core/diagnostics/crash/stall_locks_logic.hpp"

#include <cstdio>

namespace sl = runtime::stall_locks;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

int main()
{
    const uint32_t tids[] = {100, 200, 300};
    const sl::Section good{~0ull, -6, 1, 200, 0, 0x20007d0};
    CHECK(sl::held(good, 100, tids, 3));
    CHECK(!sl::held(good, 200, tids, 3));
    sl::Section s = good;
    s.owner = 400;
    CHECK(!sl::held(s, 100, tids, 3));
    s = good;
    s.lock_count = -1;
    CHECK(!sl::held(s, 100, tids, 3));
    s = good;
    s.lock_count = -5;
    CHECK(!sl::held(s, 100, tids, 3));

    const sl::Section wine{~0ull, 1, 1, 200, 0, 0};
    CHECK(sl::held(wine, 100, tids, 3));
    CHECK(!sl::held(wine, 200, tids, 3));
    s = wine;
    s.lock_count = 4;
    s.recursion = 3;
    CHECK(sl::held(s, 100, tids, 3));
    s.lock_count = 2;
    CHECK(!sl::held(s, 100, tids, 3));
    s = wine;
    s.lock_count = 0;
    CHECK(!sl::held(s, 100, tids, 3));
    s = wine;
    s.lock_count = 0x10000;
    CHECK(!sl::held(s, 100, tids, 3));
    const sl::Section wine_free{~0ull, -1, 0, 0, 0, 0}, wine_leaving{~0ull, 1, 0, 0, 0, 0}, zeroed{};
    CHECK(!sl::held(wine_free, 100, tids, 3));
    CHECK(!sl::held(wine_leaving, 100, tids, 3));
    CHECK(!sl::held(zeroed, 100, tids, 3));

    s = good;
    s.recursion = 0;
    CHECK(!sl::held(s, 100, tids, 3));
    s = good;
    s.debug = 0x1234567;
    CHECK(!sl::held(s, 100, tids, 3));
    s = good;
    s.owner = 0x1000000c8ull;
    CHECK(!sl::held(s, 100, tids, 3));

    int reads = 0;
    auto read = [&](uint64_t at, sl::Section &out) {
        reads++;
        out = {};
        if (at == 0x50000)
            return false;
        if (at == 0x60000)
            out = good;
        return true;
    };
    const uint64_t v[] = {0, 5, 0x50000, 0x50000, 0x50001, ~0ull, 0x70000, 0x60000, 0x60000};
    sl::Section out{};
    CHECK(sl::find(v, 9, 100, tids, 3, read, out) == 7);
    CHECK(out.owner == 200);
    CHECK(reads == 3);
    CHECK(sl::find(v, 7, 100, tids, 3, read, out) == -1);

    const int two[] = {1, 0, 0, -1};
    CHECK(sl::ring(two, 4, 0) == 2);
    CHECK(sl::ring(two, 4, 1) == 2);
    CHECK(sl::ring(two, 4, 2) == 0);
    CHECK(sl::ring(two, 4, 3) == 0);
    std::printf(g_fail ? "%d check(s) failed\n" : "stall locks: all checks passed\n", g_fail);
    return g_fail != 0;
}
