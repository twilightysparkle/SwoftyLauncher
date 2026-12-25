// Host-native unit test for the core's cutscene car guard (native/src/core/guards/career/cutscene_car_logic.hpp).
// Built and run by native/test/run_tests.sh cutscene_car.

#include "core/guards/career/cutscene_car_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace cc = runtime::cutscene_car;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct Actor {
    static constexpr uint64_t AT = 0x3c0a5ef10;
    std::vector<uint8_t> bytes = std::vector<uint8_t>(0x400);
    int reads = 0;

    void put(uint64_t at, uint32_t v) { std::memcpy(bytes.data() + at, &v, 4); }

    bool operator()(uint64_t at, uint32_t &out)
    {
        reads++;
        if (at < AT || at + 4 > AT + bytes.size())
            return false;
        std::memcpy(&out, bytes.data() + (at - AT), 4);
        return true;
    }
};

int main()
{
    expect(cc::missing(0) && !cc::missing(0x1a2b3c4d0), "only a null car is missing");
    expect(cc::kind(0x03850000) == 0 && cc::id(0x03850000) == 901, "handle 03850000 is the stock car 901");
    expect(cc::kind(0x40050001) == 1 && cc::id(0x40050001) == 0x4005, "a custom car's handle has kind 1");

    Actor actor;
    actor.put(cc::ACTOR_VEHICLE, 0x03850000);
    actor.put(cc::ACTOR_DRIVER, 50u << 16);
    actor.put(cc::ACTOR_TEAM, 478u << 16);
    auto read = [&](uint64_t at, uint32_t &out) { return actor(at, out); };

    cc::Lost lost = cc::note(0, Actor::AT, read);
    expect(lost.known && lost.vehicle == 0x03850000 && lost.driver == 50u << 16 && lost.team == 478u << 16,
           "a car that was not found is noted with its driver and team");
    char text[96];
    expect(std::string(cc::describe(lost, text, sizeof text)) == "car 901 (kind 0, handle 03850000) of driver 50, team 478",
           "the line names the car, its handle, the driver and the team");

    actor.reads = 0;
    cc::Lost found = cc::note(0x1a2b3c4d0, Actor::AT, read);
    expect(!found.known && actor.reads == 0, "a car that was found leaves no note and reads nothing");
    expect(!cc::note(0, 0, read).known && actor.reads == 0, "no actor is not read");
    expect(!cc::note(0, 0x10, read).known, "an actor that cannot be read leaves no note");
    expect(std::string(cc::describe({}, text, sizeof text)) == "a scene driver's car", "without a note the line names no car");

    char widest[96];
    cc::Lost most{true, 0xffffffff, 0xffffffff, 0xffffffff};
    expect(std::string(cc::describe(most, widest, sizeof widest)) ==
               "car 65535 (kind 255, handle ffffffff) of driver 65535, team 65535",
           "the longest line fits");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
