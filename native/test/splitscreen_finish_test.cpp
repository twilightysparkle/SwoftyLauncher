// Host-native unit test for the core's split-screen finish guard
// (native/src/core/guards/session/splitscreen_finish_logic.hpp).
// Built and run by native/test/run_tests.sh splitscreen_finish.

#include "core/guards/session/splitscreen_finish_logic.hpp"

#include <cstdio>
#include <cstring>

namespace sf = runtime::splitscreen_finish;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static bool says(const sf::Note &n, const char *text)
{
    char out[160];
    sf::describe(n, out, sizeof out);
    return std::strstr(out, text) != nullptr;
}

int main()
{
    unsigned char component[0x40] = {};
    const uintptr_t at = reinterpret_cast<uintptr_t>(component);
    expect(sf::driver_missing(nullptr), "no component is skipped");
    expect(sf::driver_missing(component), "a component with no in-car driver is skipped");
    const uintptr_t driver = 0x1234;
    std::memcpy(component + sf::kDriver, &driver, sizeof driver);
    expect(!sf::driver_missing(component), "a component with an in-car driver is left to the game");

    sf::Notes notes;
    expect(says(notes.of(at), "no refusal"), "nothing noted reads as nothing seen");
    notes.add({.self = at + sf::kSpawnSelf, .why = sf::Refusal::entrant, .car = 3});
    expect(says(notes.of(at), "no entrant for car 3"), "the spawn step's this is found by its component");
    expect(notes.of(0).why == sf::Refusal::none, "no component finds nothing");
    notes.add({.self = at + sf::kSpawnSelf, .why = sf::Refusal::driver, .car = 4, .has_team_entry = true});
    expect(says(notes.of(at), "car 4, driver missing, team entry found"), "the latest refusal replaces the one before");

    sf::Note team{.self = at + sf::kSpawnSelf, .why = sf::Refusal::animation, .car = 5};
    std::snprintf(team.team, sizeof team.team, "%s", "vk_arc");
    notes.add(team);
    expect(says(notes.of(at), "no animation set for team \"vk_arc\" (car 5)"), "a team with no animation set is named");

    for (size_t i = 1; i < sf::Notes::kSlots; i++)
        notes.add({.self = 0x1000 * i, .why = sf::Refusal::entrant});
    expect(notes.of(at).why == sf::Refusal::animation, "a full table still holds the first");
    notes.add({.self = 0x1000 * sf::Notes::kSlots, .why = sf::Refusal::entrant});
    expect(notes.of(at).why == sf::Refusal::none, "one more drops the oldest");

    return failed ? 1 : 0;
}
