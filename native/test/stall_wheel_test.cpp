// Host-native unit test for the load-stall report's Thrustmaster line (native/src/core/diagnostics/crash/stall_wheel_logic.hpp):
// the two hangs with a job thread waiting in tm_api_lib_x64.dll while F1 25 closed a device (Steam and EA 1.0.145), and
// the stacks that must not be named. Built and run by native/test/run_tests.sh stall_wheel.

#include "core/diagnostics/crash/stall_wheel_logic.hpp"

#include <cstdio>

namespace sw = runtime::stall_wheel;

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
    const uint8_t close[sw::kCloseCall] = {0x45, 0x8d, 0x41, 0x04, 0x41, 0x8d, 0x49, 0x09, 0xe8, 0xf1, 0x6c, 0x43, 0x00};
    uint8_t other[sw::kCloseCall];
    std::memcpy(other, close, sizeof other);
    other[7] = 0x0a;
    CHECK(sw::close_call(close));
    CHECK(!sw::close_call(other));

    const sw::Frame system{}, library{.library = true}, talk{.library = true, .entry = "talk"}, game{.game = true},
        closing{.game = true, .close = true};

    const sw::Frame hang[] = {system, system, library, talk, game, game, closing, game, game};
    CHECK(sw::call_of(hang, 9) == sw::Call::close);
    CHECK(sw::call_of(hang, 6) == sw::Call::other);
    CHECK(sw::call_of(hang, 4) == sw::Call::none);

    const sw::Frame asks[] = {system, talk, game, game, game, game, closing};
    CHECK(sw::call_of(asks, 7) == sw::Call::other);
    const sw::Frame apart[] = {system, talk, game, system, closing};
    CHECK(sw::call_of(apart, 5) == sw::Call::other);

    const sw::Frame own_thread[] = {system, system, library, system, system};
    CHECK(sw::call_of(own_thread, 5) == sw::Call::none);
    const sw::Frame no_wheel[] = {system, game, closing};
    CHECK(sw::call_of(no_wheel, 3) == sw::Call::none);
    CHECK(sw::call_of(nullptr, 0) == sw::Call::none);

    CHECK(std::strstr(sw::text(sw::Call::close), "closing a Thrustmaster device"));
    CHECK(!std::strstr(sw::text(sw::Call::other), "closing"));
    std::printf(g_fail ? "%d check(s) failed\n" : "stall wheel: all checks passed\n", g_fail);
    return g_fail != 0;
}
