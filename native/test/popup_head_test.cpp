// Host-native unit test for the popup setup's constructor check (native/src/core/frontend/popup/head_logic.hpp): it
// passes on the game's own bytes, on bytes an addon's hook wrote over, and fails on another function. Built and run by
// native/test/run_tests.sh popup_head.

#include "core/frontend/popup/head_logic.hpp"

#include <cstdio>

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    const uint8_t want[] = {0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30};
    const uint8_t hooked[] = {0xE9, 0x8B, 0x69, 0xE9, 0x11, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30};
    const uint8_t other[] = {0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48};
    auto none = [](size_t) { return -1; };
    auto under_jump = [&](size_t i) { return i < 5 ? int(want[i]) : -1; };

    expect(frontend::popup::head_matches(want, want, sizeof want, none), "the game's own head matches");
    expect(!frontend::popup::head_matches(hooked, want, sizeof want, none), "a jump with no record under it does not");
    expect(frontend::popup::head_matches(hooked, want, sizeof want, under_jump), "a hooked head matches the bytes under it");
    expect(!frontend::popup::head_matches(other, want, sizeof want, none), "another function does not match");
    expect(!frontend::popup::head_matches(other, want, sizeof want, under_jump), "nor with a hook on it");

    std::printf("%s\n", failed ? "popup head test FAILED" : "popup head test passed");
    return failed ? 1 : 0;
}
