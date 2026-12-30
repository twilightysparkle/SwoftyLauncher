// Host-native unit test for the core's race control car guard (native/src/core/guards/session/race_event_car_logic.hpp).
// Built and run by native/test/run_tests.sh race_event_car.

#include "core/guards/session/race_event_car_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>

namespace re = runtime::race_event_car;

static int failures;

static void expect(bool ok, const char *what)
{
    if (!ok) {
        std::printf("FAIL %s\n", what);
        failures++;
    }
}

static std::map<uintptr_t, uint8_t> memory;

template <class V> static void put(uintptr_t at, const V &value)
{
    uint8_t bytes[sizeof value];
    std::memcpy(bytes, &value, sizeof value);
    for (size_t i = 0; i < sizeof value; i++)
        memory[at + i] = bytes[i];
}

static const auto peek = [](uintptr_t from, auto &to) {
    uint8_t bytes[sizeof to];
    for (size_t i = 0; i < sizeof to; i++) {
        const auto found = memory.find(from + i);
        if (found == memory.end())
            return false;
        bytes[i] = found->second;
    }
    std::memcpy(&to, bytes, sizeof to);
    return true;
};

// A list of one car, vehicle id 3, with an empty cache, and the memory the cache slot for 0xff falls on.
static void decisions()
{
    namespace pc = runtime::penalty_car;
    const uintptr_t list = 0x1000, slots = 0x2000, entry = 0x10000;
    for (uintptr_t id = 0; id < 0x100; id++)
        put(list + re::CACHE + id * sizeof(uintptr_t), uintptr_t(0));
    put(list + pc::LIST, slots);
    put(list + pc::LIST_END, slots + sizeof(uintptr_t));
    put(slots, entry);
    put(entry + pc::ENTRY_CAR, entry + 0x100);
    put(entry + 0x100 + pc::CAR_DATA, entry + 0x200);
    put(entry + 0x200 + pc::DATA_INDEX, uint8_t(3));

    for (unsigned type = 0; type < 0x100; type++) {
        const bool grid = type >= 0x39 && type <= 0x3b;
        const auto decide = [&](uint8_t vehicle) { return re::decide(list, vehicle, uint8_t(type), peek); };
        expect(decide(re::NO_CAR) == (grid ? re::Act::skip : re::Act::log_no_car), "only a grid penalty with no car is skipped");
        expect(decide(3) == re::Act::leave, "an event for a listed car is the game's");
        expect(decide(7) == re::Act::log_unlisted, "a real id the list does not hold is never skipped");
    }
    expect(re::decide(list, 0xff, 0x11, peek) == re::Act::log_no_car, "type 0x11 with no car is not dropped");
    expect(re::decide(list, 0xff, 0x39, peek) == re::Act::skip, "a grid penalty with no car is dropped");
    expect(re::decide(list, 3, 0x39, peek) == re::Act::leave, "a grid penalty for a car is untouched");

    put(list + re::CACHE + 0xff * sizeof(uintptr_t), uintptr_t(0x1234));
    expect(re::decide(list, 0xff, 0x39, peek) == re::Act::skip, "whatever the slot past the cache holds");
    put(list + re::CACHE + 7 * sizeof(uintptr_t), entry);
    expect(re::decide(list, 7, 0x39, peek) == re::Act::leave, "a cached car is the game's");
    expect(re::decide(0x9000, 7, 0x39, peek) == re::Act::leave, "a cache that does not read is left alone");
}

int main()
{
    decisions();
    auto code = re::NEXT_CODE;
    expect(re::next_matches(code), "the next event code");
    code[8] = 0x44;
    code[25] = 0xac;
    expect(re::next_matches(code), "its displacements differ by build");
    code[0] = 0x90;
    expect(!re::next_matches(code), "other code at the next event");

    re::Filed filed;
    uint32_t driver = 0;
    expect(!filed.driver(0x39, 0, driver), "nothing filed");
    expect(re::detail(filed, 0x39, 22) == ": 22 grid places", "a penalty with no noted driver");
    filed.note(0x2f, 720896, 22);
    filed.note(0x30, 1, 5);
    filed.note(0x3d, 2, 22);
    expect(filed.driver(0x39, 22, driver) && driver == 720896, "the driver of the queued penalty");
    expect(!filed.driver(0x39, 3, driver), "other places are not that penalty");
    expect(!filed.driver(0x3b, 22, driver), "another kind is not that penalty");
    expect(re::detail(filed, 0x39, 22) == ": 22 grid places for driver id 720896", "the line names the driver");
    expect(re::detail(filed, 0x0e, 22).empty(), "an event that is no grid penalty adds nothing");

    if (failures)
        return 1;
    std::printf("race control car guard: ok\n");
    return 0;
}
