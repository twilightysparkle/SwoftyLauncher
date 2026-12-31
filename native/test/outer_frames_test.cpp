// Host-native unit test for the frames a stack overflow's report keeps from the far end of the walk
// (native/src/core/diagnostics/crash/outer_frames_logic.hpp). Built and run by native/test/run_tests.sh outer_frames.

#include "core/diagnostics/crash/outer_frames_logic.hpp"

#include <cstdio>

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static bool keeps(int added, int first)
{
    crash::outer::Frames f;
    for (int i = 0; i < added; i++)
        f.add(1000 + i, 2000 + i);
    int next = first;
    bool ok = f.skipped() == first;
    f.each([&](int i, uint64_t rip, uint64_t rsp) { ok = ok && i == next++ && rip == 1000u + i && rsp == 2000u + i; });
    return ok && next == added;
}

int main()
{
    constexpr int KEPT = crash::outer::KEPT;
    expect(keeps(0, 0), "nothing added, nothing kept");
    expect(keeps(3, 0), "a short tail is kept whole, in order");
    expect(keeps(KEPT, 0), "a full tail skips nothing");
    expect(keeps(KEPT + 1, 1), "one past full drops the innermost");
    expect(keeps(1000, 1000 - KEPT), "a deep walk keeps its outermost frames, innermost first");

    std::printf("%s\n", failed ? "outer frames test FAILED" : "outer frames test passed");
    return failed ? 1 : 0;
}
