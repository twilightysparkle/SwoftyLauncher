#pragma once
#include <cstdint>
#include <string>

#include "platform.hpp"
#include "recording.hpp"

// The weather on a guest's screen. The game's own second takes the weather over
// and has the race page show it and its forecast; a guest's game runs no
// seconds of its own, so its page would stay as the session began. Each game
// makes a session's whole weather from a seed before it starts. Offsets: Steam
// and Epic 1.11.0 alike (rva 0x22fd3c0, 0x22f6210, 0x22f8770).
namespace f1m::weather {

// In the sim: the weather and the race page.
inline constexpr uintptr_t SKY = 0x99b510, PAGE = 0xa0d438;
// In the weather: the plan (data, count, a step's first byte is its state), the
// weather now, laid out as a recorded second, the seed, the session the plan is
// of and its length in seconds.
inline constexpr uintptr_t PLAN = 0x20, PLAN_COUNT = 0x28, PLAN_STRIDE = 0x28, NOW = 0x228, SEED = 0x481b8, NUMBER = 0x481d8,
                           LENGTH = 0x481f8;
inline constexpr int32_t MAX_PLAN = 1024;
static_assert(SKY + 0x8b0 == recording::WEATHER);
// In the page: its sim, a forecast per team, the session, the weather and which
// team is the player's.
inline constexpr uintptr_t OF_SIM = 0xd0, TEAMS = 0x120, OF_SESSION = 0x190, OF_SKY = 0x1a0, OWN = 0x1c0;
// How often the forecast is made again while the weather stays, in seconds of
// the race.
inline constexpr float EVERY = 60;

// What two games of a room compare to know that they made the same weather:
// "session 2, seed 1a2b, 3600 s, 60 steps 0123abcd". "" while there is none.
std::string plan(Platform &p, uintptr_t sim);

class Page {
public:
    // Has the page of `sim` show the weather at its clock with the game's own
    // function `show`, when that changed or the forecast is old. Why it could
    // not, "" else; it is off then until reset.
    std::string follow(Platform &p, uintptr_t sim, uintptr_t show);
    void reset() { *this = {}; }
    unsigned shown() const { return shown_; }

private:
    bool off_ = false;
    int state_ = -1, planned_ = -1;
    float at_ = 0;
    unsigned shown_ = 0;
};

} // namespace f1m::weather
