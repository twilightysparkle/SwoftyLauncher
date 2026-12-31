// Host-native unit test for the core's cutscene driver guard (native/src/core/guards/career/cutscene_driver_logic.hpp).
// Built and run by native/test/run_tests.sh cutscene_driver.

#include "core/guards/career/cutscene_driver_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace cd = runtime::cutscene_driver;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static bool unchecked(std::vector<uint8_t> code)
{
    code.resize(cd::AFTER_BYTES);
    return cd::unchecked(code.data());
}

int main()
{
    // What follows the call at each kind of caller, from F1_25.exe 1.0.145.
    expect(unchecked({0x8b, 0x10, 0x48, 0x89, 0xf9}), "a scene that reads the record's id at once");
    expect(unchecked({0x48, 0x89, 0xc7, 0x48, 0x89, 0xf1, 0xba, 0x01, 0, 0, 0}), "the TV screens' first place");
    expect(unchecked({0x48, 0x89, 0xc3, 0x48, 0x89, 0xf1, 0xba, 0x02, 0, 0, 0}), "the TV screens' second");
    expect(unchecked({0x48, 0x8b, 0x0d, 0x85, 0x54, 0xcf, 0x05, 0x48, 0x8b, 0x89, 0x90, 0x02, 0, 0, 0x0f, 0xb6}),
           "a scene that reads the record's byte");
    expect(!unchecked({0x48, 0x85, 0xc0, 0x74, 0x0d, 0x8b, 0x10}), "parc ferme's cars test the answer");
    expect(!unchecked({0x48, 0x85, 0xc0, 0x0f, 0x84, 0x67, 0xff, 0xff, 0xff}), "as does the animated scene update");
    expect(!unchecked({0x49, 0x89, 0xc6, 0xba, 0x01, 0, 0, 0, 0xe8}), "the podium assets' first place is left alone");
    expect(!unchecked({0x48, 0x89, 0xc3, 0xba, 0x02, 0, 0, 0, 0xe8}), "their second");
    expect(!unchecked({0x48, 0x89, 0xc7, 0x4d, 0x85, 0xf6, 0x74, 0x0e}), "their third");
    expect(!unchecked({0x48, 0x89, 0xc7, 0x44, 0x89, 0xea, 0xe8}), "the slot car spawn");
    expect(!unchecked({0x49, 0x89, 0xc6, 0x48, 0x89, 0xf1, 0x31, 0xd2, 0xe8}), "the thumbnails");

    std::vector<cd::Car> cars = {{true, 23, 0}, {true, 4, 0x40}, {true, 0, 0x50}};
    auto at = [&](uint64_t s) { return cars[s]; };
    cd::Pick p = cd::pick(0, cars.size(), at);
    expect(p.record == 0x40 && p.slot == 1 && p.vehicle == 4 && p.missing == 1 && p.cars == 3,
           "first place with no record takes the next place's");
    p = cd::pick(2, cars.size(), at);
    expect(p.record == 0x40 && p.slot == 1, "the search goes round past the start");
    cars = {{true, 23, 0}, {false, 7, 0x70}, {true, 22, 0}, {true, 3, 0x30}};
    p = cd::pick(0, cars.size(), at);
    expect(p.record == 0x30 && p.slot == 3 && p.missing == 2 && p.cars == 3, "a car the session does not hold is passed over");
    cars = {{true, 23, 0}, {true, 22, 0}};
    p = cd::pick(0, cars.size(), at);
    expect(!p.record && p.slot == cd::NO_SLOT && p.missing == 2 && p.cars == 2, "none with a record gives none");
    expect(!cd::pick(0, 0, at).record && !cd::pick(0, cd::MAX_SLOTS + 1, at).record, "an unread order gives none");

    cd::Scenes scenes;
    expect(scenes.first(1, 100) && !scenes.first(1, 116) && !scenes.first(1, 30000), "a scene is logged once");
    expect(scenes.first(2, 30001) && !scenes.first(1, 89999), "each scene, while it keeps asking");
    expect(scenes.first(1, 89999 + cd::Scenes::QUIET_MS), "and again after a quiet minute");

    cd::Asked a;
    a.vehicle = 23;
    a.id = 65535;
    a.entrant = true;
    a.caller_rva = 0x36936f;
    cd::Pick stood{0x40, 1, 4, 6, 24};
    std::string line = cd::line(a, stood);
    expect(line.find("car 23 (entrant driver type 0, id 65535)") != std::string::npos &&
               line.find("+0x36936f") != std::string::npos && line.find("may show another driver") != std::string::npos &&
               line.find("6 of 24 cars have no driver record") != std::string::npos,
           "the line names the car, the entrant, the scene and the count");
    expect(cd::line(a, cd::Pick{}).find("nothing stands in") != std::string::npos, "and says when nothing stands in");

    return failed ? 1 : 0;
}
