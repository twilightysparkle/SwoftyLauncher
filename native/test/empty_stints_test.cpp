// Host-native unit test for the core's empty stint list guard (native/src/core/guards/session/empty_stints_logic.hpp).
// Built and run by native/test/run_tests.sh empty_stints.

#include "core/guards/session/empty_stints_logic.hpp"

#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace es = runtime::empty_stints;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static std::vector<std::string> bytes_of(const char *pattern)
{
    std::vector<std::string> out;
    for (const char *p = pattern; *p; p += p[2] ? 3 : 2)
        out.emplace_back(p, 2);
    return out;
}

static bool at(const std::vector<std::string> &b, size_t from, const std::vector<std::string> &want)
{
    if (from + want.size() > b.size())
        return false;
    for (size_t i = 0; i < want.size(); i++)
        if (b[from + i] != want[i])
            return false;
    return true;
}

static void site(const char *what, const char *pattern, uintptr_t none, const char *landing)
{
    auto b = bytes_of(pattern);
    bool loads =
        b.size() > 13 && b[1] == "8B" && at(b, 3, bytes_of("D0 00 00 00")) && b[8] == "8B" && at(b, 10, bytes_of("D8 00 00 00"));
    expect(loads, (std::string(what) + ": the hooked bytes are the loads of the list's begin and end").c_str());
    expect(at(b, none, bytes_of(landing)), (std::string(what) + ": the no stint path is where it lands").c_str());
}

int main()
{
    alignas(8) uint8_t strategy[0x100] = {};
    auto vector = [&](uint64_t begin, uint64_t end) {
        std::memcpy(strategy + es::WORKING_BEGIN, &begin, sizeof begin);
        std::memcpy(strategy + es::WORKING_END, &end, sizeof end);
    };

    expect(es::no_stints(strategy), "a list that was never allocated is empty");
    vector(0x30d1eca0, 0x30d1eca0);
    expect(es::no_stints(strategy), "a cleared list is empty");
    vector(0x30d1eca0, 0x30d1ecd8);
    expect(!es::no_stints(strategy), "a car with one stint runs the game's code");
    expect(!es::no_stints(nullptr), "no strategy is left to the game");

    strategy[es::CAR_INDEX] = 10;
    expect(es::car_of(strategy) == 10, "the car index is read at +0xc4");

    vector(0, 0);
    expect(es::skip_to(strategy, 0x1000, 0x51) == 0x1051, "a reader of an empty list goes to its no stint path");
    vector(0x30d1eca0, 0x30d1ecd8);
    expect(es::skip_to(strategy, 0x1000, 0x51) == 0, "a reader of a filled list runs the game's code");
    site("wheel display", es::WHEEL_DISPLAY, es::WHEEL_DISPLAY_NONE, "BD 01 00 00 00");
    site("tyre performance row", es::TYRE_ROW, es::TYRE_ROW_NONE, "48 8B 87 88 02 00 00");
    site("racing line", es::RACING_LINE, es::RACING_LINE_NONE, "45 31 C9");
    site("final lap test", es::FINAL_LAP, es::FINAL_LAP_NONE, "C5 C8 57 F6");
    site("pit lap value", es::PIT_LAP_VALUE, es::PIT_LAP_VALUE_NONE, "C5 F8 28 C6");

    site("laps to the stop", es::LAPS_TO_STOP, es::LAPS_TO_STOP_NONE, "C5 F8 28 C6");
    site("stint laps left", es::STINT_LAPS_LEFT, es::STINT_LAPS_LEFT_NONE, "48 83 C4 20");

    {
        auto loop = bytes_of(es::PIT_LAP_FLAG_LOOP);
        expect(at(loop, es::PIT_LAP_FLAG_LOOP_NONE, bytes_of("C5 F8 28 C6")),
               "pit lap flag: the no stint path is where it lands");
    }
    for (int padding : {0, 1, 2}) {
        const uint8_t loads[] = {0x48, 0x8B, 0x8F, 0xD0, 0, 0, 0, 0x48, 0x8B, 0x97, 0xD8, 0, 0, 0};
        const uint8_t step[] = {0x48, 0x83, 0xC1, 0x38};
        uint8_t code[0x40] = {};
        std::memcpy(code, loads, sizeof loads);
        code[14] = 0xEB;
        code[15] = uint8_t(4 + padding);
        std::memset(code + 16, 0x90, padding);
        std::memcpy(code + 16 + padding, step, sizeof step);
        const uint8_t *found = es::pit_lap_flag_load(code + 20 + padding);
        expect(found == (padding < 2 ? code : nullptr), "the pit lap flag's loads are found before its padded loop");
    }

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
