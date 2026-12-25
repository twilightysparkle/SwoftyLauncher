// Host-native unit test for the core's particle lifetime guard (native/src/core/guards/engine/particle_life_logic.hpp).
// Built and run by native/test/run_tests.sh particle_life.

#include "core/guards/engine/particle_life_logic.hpp"

#include <cstdio>
#include <cstring>
#include <vector>

namespace pl = runtime::particle_life;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static uint32_t bits(float f)
{
    uint32_t b;
    std::memcpy(&b, &f, 4);
    return b;
}

int main()
{
    expect(pl::not_a_number(0x7fc00000) && pl::not_a_number(0xffc00000) && pl::not_a_number(0x7f800001),
           "quiet, negative and signalling values are not a number");
    expect(!pl::not_a_number(0x7f800000) && !pl::not_a_number(0xff800000) && !pl::not_a_number(0) &&
               !pl::not_a_number(0x80000000) && !pl::not_a_number(bits(-83.5f)),
           "infinities, zeros and ordinary values are left alone");

    expect(pl::values_in(0x1000, 0x1010) == 4, "a vector of 16 bytes holds 4 values");
    expect(pl::values_in(0, 0x1010) == 0 && pl::values_in(0x1000, 0x1000) == 0 && pl::values_in(0x1010, 0x1000) == 0,
           "no vector, an empty one and a reversed one hold none");
    expect(pl::values_in(0x1001, 0x1011) == 0 && pl::values_in(0x1000, 0x1011) == 0, "a crooked pointer holds none");
    expect(pl::values_in(0x1000, 0x1000 + 4 * pl::MAX_VALUES) == pl::MAX_VALUES &&
               pl::values_in(0x1000, 0x1004 + 4 * pl::MAX_VALUES) == 0,
           "a vector past the limit is not read");

    std::vector<uint32_t> good = {bits(1.5f), 0x7f800000, 0, 0x80000000, bits(-2.0f)}, same = good;
    pl::Cleared none = pl::clear(good.data(), good.size());
    expect(none.count == 0 && good == same, "values that are all numbers stay as they are");
    expect(pl::clear(nullptr, 0).count == 0, "no values are no work");

    std::vector<uint32_t> bad = {bits(1.5f), 0xffc00000, bits(3.0f), 0x7fc00000};
    pl::Cleared two = pl::clear(bad.data(), bad.size());
    expect(two.count == 2 && two.first == 1, "both bad values are counted, the first by its index");
    expect(bad == std::vector<uint32_t>({bits(1.5f), 0, bits(3.0f), 0}), "only the bad values become 0");
    expect(pl::clear(bad.data(), bad.size()).count == 0, "a second pass finds nothing");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
