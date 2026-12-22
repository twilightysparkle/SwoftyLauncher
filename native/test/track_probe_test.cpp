// Host-native unit test for the core's track probe set guard (native/src/core/guards/session/track_probe_logic.hpp).
// Built and run by native/test/run_tests.sh track_probe.

#include "core/guards/session/track_probe_logic.hpp"

#include <cstdio>

namespace tp = runtime::track_probe;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    uintptr_t entries[13] = {};
    for (int i = 0; i < 12; i++)
        entries[i] = 0x1000 + uintptr_t(i);
    const uintptr_t begin = reinterpret_cast<uintptr_t>(entries), end = begin + 12 * sizeof(uintptr_t);

    expect(!tp::missing(0, begin, end), "the first entry is read");
    expect(!tp::missing(11, begin, end), "the 12th entry is read");
    expect(tp::missing(12, begin, end), "a 13th is past the set");
    expect(tp::missing(12, begin, end + sizeof(uintptr_t)), "a null entry inside the set is missing too");
    expect(tp::missing(0, 0, 0), "an empty set has no entry");
    expect(tp::missing(0, end, begin), "a set that ends before it begins has none");

    expect(tp::empty_exit(0x142e4c29e, 0xa3) == 0x142e4c32c, "the exit is the unknown probe set's");

    tp::Tally tally;
    expect(tally.first(), "the first skip is logged");
    expect(!tally.first(), "later ones are not");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
