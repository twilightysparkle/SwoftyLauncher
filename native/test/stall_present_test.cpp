// Host-native unit test for the load-stall report's NVIDIA Smooth Motion line
// (native/src/core/diagnostics/crash/stall_present_logic.hpp): the two stacks of the freezes seen, and the stacks that
// must not be named. Built and run by native/test/run_tests.sh stall_present.

#include "core/diagnostics/crash/stall_present_logic.hpp"

#include <cstdio>

namespace sp = runtime::stall_present;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

template <int N> static bool presents(const sp::Part (&f)[N]) { return sp::presents(f, N); }
template <int N> static bool waits(const sp::Part (&f)[N]) { return sp::waits(f, N); }

int main()
{
    using enum sp::Part;

    CHECK(sp::changes_window("NtUserSetWindowLong"));
    CHECK(sp::changes_window("NtUserSetWindowLongPtr"));
    CHECK(sp::changes_window("NtUserSetWindowPos"));
    CHECK(!sp::changes_window("NtUserGetMessage"));
    CHECK(!sp::changes_window(nullptr));

    CHECK(presents({window_call, other, dxgi, dxgi, other, other, streamline, streamline, other, layer, layer}));
    CHECK(presents({window_call, dxgi, other, streamline, layer}));
    CHECK(!presents({other, dxgi, streamline, layer}));
    CHECK(!presents({window_call, dxgi, layer}));
    CHECK(!presents({window_call, dxgi, streamline, game}));
    CHECK(!presents({window_call, streamline, layer}));
    CHECK(!sp::presents(nullptr, 0));

    CHECK(waits({system, system, system, layer, layer, game, game}));
    CHECK(!waits({system, system, layer, layer, system}));
    CHECK(!waits({system, other, layer, game}));
    CHECK(!waits({layer, game}));
    CHECK(!waits({system, game, layer}));
    CHECK(!waits({system, system}));

    if (!g_fail)
        std::puts("stall_present: ok");
    return g_fail ? 1 : 0;
}
