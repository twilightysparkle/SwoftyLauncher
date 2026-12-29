// Host-native unit test for the core's pit strategy stint guard (native/src/core/guards/session/pit_stint_logic.hpp).
// Built and run by native/test/run_tests.sh pit_stint.

#include "core/guards/session/pit_stint_logic.hpp"

#include <cstdio>

namespace ps = runtime::pit_stint;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    expect(ps::no_compound(0xffffffff), "the preset -1 is skipped");
    expect(ps::no_compound(0x00000000ffffffffull), "-1 in the low half is skipped whatever the high half holds");
    expect(!ps::no_compound(0), "compound 0 runs the game's code");
    expect(!ps::no_compound(5), "any other compound runs the game's code");
    expect(!ps::no_compound(0xffffffff00000003ull), "only the low half is read, as the game reads r13d");
    int asked = -1;
    auto list = [&asked](int32_t compound) -> uint64_t {
        asked = compound;
        return compound == 3 ? 0 : 0x152fa3c0;
    };
    expect(ps::skip(0xffffffff, list) == ps::Skip::no_compound && asked == -1, "no compound skips without reading a list");
    expect(ps::skip(2, list) == ps::Skip::none && asked == 2, "a compound with a tyre list runs the game's code");
    expect(ps::skip(3, list) == ps::Skip::no_list, "a compound without a tyre list is skipped");
    expect(ps::skip(0xffffffff00000001ull, list) == ps::Skip::none && asked == 1, "the list is asked for the low half");
    expect(ps::stint_count(0x1000, 0x1000 + 2 * ps::STINT_SIZE) == 2, "the stints are counted");
    expect(ps::stint_count(0, 0) == 0, "no stints count as none");
    expect(ps::stint_count(0x2000, 0x1000) == 0, "a reversed vector counts as none");
    return failed ? 1 : 0;
}
