#pragma once

#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "platform.hpp"

// All a car's set-up screen decides, as one order: fuel, tyre set, the five set-up values and the qualifying run plan.
// A guest's game works several of them out itself (the fuel of a run plan, a reverted set-up), so its own state after
// each change is what goes to the host's game, not the event's arguments. The game's own fuel and tyre handlers are no
// use there: they look the car up in the pre-session screen's table with no check for a car that is not in it.
namespace f1m::car_setup {

// From the car's stored set-up: where the values on the pre-session screen are, which that screen's sliders write.
inline constexpr uintptr_t SHOWN = 0xc04, STORED = 0x1d3c;
// RaceSimCar. CAR_FUEL_KG is what the car drives with; a start puts the stored set-up's there (rva 0x2251100).
inline constexpr uintptr_t CAR_SETUP = 0xed0, CAR_PLAN = 0xf10, CAR_FUEL_KG = 0x778;
// The car's tyre sets, from the weekend object: a TArray of 0x1c-byte sets, each with its tyre type at +1.
inline constexpr uintptr_t TYRE_SETS = 0x460, TYRE_SETS_STRIDE = 0x50, TYRE_SET_SIZE = 0x1c, TYRE_SET_TYPE = 1;
// The qualifying run plans of the player's two cars, from the sim.
inline constexpr uintptr_t PLANS = 0xa12958, PLAN_STRIDE = 0x10;
// The session's stage byte, from [sim + sim::SESSION].
inline constexpr uintptr_t STAGE = 0x5d5de;
// Its values with a race start (rva 0x232e760).
inline constexpr uint8_t RACE = 6, SPRINT = 7;
// The pending block's set-up fields.
inline constexpr uintptr_t PARTS_ON = 0x1c, PARTS = 0x20, TYRE_ON = 0x34, TYRE_ID = 0x35, FUEL_ON = 0x38, FUEL = 0x3c,
                           SUBMITTED = 0x40;
inline constexpr int32_t MAX_PLAN_LAPS = 50;

struct Plan {
    int32_t flying = 1, extra_fuel = 0;
    bool cooldown = false;
    bool operator==(const Plan &) const = default;
};

struct Values {
    float fuel = 0;
    uint8_t tyre_type = 0, tyre_id = 0;
    // Toe, camber, anti-roll bars, front wing, rear wing, each 0..1 as the game's sliders hold them.
    std::array<float, 5> parts{};
    std::optional<Plan> plan;
    // Given between runs of a running session, by the screen's confirm.
    bool submit = false;
    // Whether the car starts the coming session on this tyre set; else the game picks the set.
    bool start_tyre = true;
};

// The compound of a tyre set of the car, from the race handlers' `this`.
std::optional<uint8_t> tyre_type(Platform &p, uintptr_t handlers, unsigned car, uint8_t id);
// In a set: its number, how much is left of each of its four tyres (floats, 1 for a new one), and a byte that is not 0
// once the car has it no more (rva 0x21f1890, 0x2262480). Save_CarTyreAllocation has the same fields.
inline constexpr uintptr_t TYRE_SET_LEFT = 4, TYRE_SET_AWAY = 0x18;
inline constexpr int32_t MAX_TYRE_SETS = 64;
struct TyreSet {
    uint8_t id = 0, type = 0;
    // Of the most worn of the four, in whole percent, 100 only for a new set. A set on the car keeps what it had when it
    // came on.
    uint8_t left = 0;
    bool away = false;
};
// Every tyre set of the car, and none when one of them does not read as a set.
std::optional<std::vector<TyreSet>> tyre_sets(Platform &p, uintptr_t handlers, unsigned car);
// Which parts of the car get replaced in qualifying: a byte per EPartType (rva 0x2262e90).
inline constexpr uintptr_t REPLACED = 0xcf8;
inline constexpr uint8_t PARTS_COUNT = 9;
// Whether the weekend shows the part as `on`, and nothing when it does not read.
std::optional<bool> part_is(Platform &p, uintptr_t handlers, unsigned car, uint8_t part, bool on);
// Whether the running or coming session is a qualifying one, which the run plan is for.
bool qualifying(Platform &p, uintptr_t sim);
// What the game holds for the car now: the pre-session screen's values before a session, else the car's own with the
// changes still waiting.
std::optional<Values> read(Platform &p, uintptr_t sim, uintptr_t handlers, unsigned car);
// The set-up the game keeps for the car, without what still waits and without a run plan.
std::optional<Values> stored(Platform &p, uintptr_t handlers, unsigned car);
std::string dump(const Values &v);
std::optional<Values> parse(std::string_view args, std::string *why);

// A change during a session: the second the car is ready in RaceSimCar, on sim::SECOND and the stage's own clock added up (rva 0x22881cf),
// and in each team's record what a change takes: seconds a unit of fuel, a tyre set, then each part of Values::parts.
inline constexpr uintptr_t CAR_READY = 0x908, STAGE_CLOCK = 0x99af2c;
inline constexpr uintptr_t TEAM_FUEL_TIME = 0x88, TEAM_TYRE_TIME = 0x8c, TEAM_PART_TIMES = 0x90;
inline constexpr float FUEL_UNIT = 1.0f / 110, SAME = 1e-4f, MAX_FITTING = 3600;
// From where the car's weekend record starts, with the set-up screen's own values: the time each part takes, the tyre
// set looked at (-1 for none), and whether the screen reads it all again.
inline constexpr uintptr_t PART_TIMES = 0xc34, LOOKED_AT_TYRE = 0xc50, CHANGED = 0xd48;
// What the sim keeps for its player's two cars alone, by the car's seat: the parts it has and the parts it is to get.
inline constexpr uintptr_t SEATS = 0x99acb0, SEAT_STRIDE = 0x130, SEAT_WANTED_COUNT = 0x128;
// What the check for a pit lane start goes through, from the weekend object, next to recording::WEEKEND_SIM.
inline constexpr uintptr_t WEEKEND_RULES = 0x2e8a8, WEEKEND_PARTS = 0x2e8b0;

struct Calls {
    // The game's UpdateCarSetup and SubmitActiveSessionSetup handlers.
    uintptr_t update = 0, submit = 0;
    // Works out which cars start from the pit lane (rva 0x22fd7d0); 0 where it isn't known.
    uintptr_t pit_lane = 0;
    // Whether another player's car can be set up while a session runs (race.control.session_setup).
    bool session = false;
};
// The seconds the crew needs for the change, as the game counts them (rva 0x138b51f0) but for the car's own team.
std::optional<float> fitting_time(Platform &p, uintptr_t sim, unsigned car, const Values &v);
// Gives the car the values and reads them back; why not, when they are not there. `note` says what went wrong after the
// car had them, and which of them it did not get.
std::optional<std::string> apply(Platform &p, uintptr_t sim, uintptr_t handlers, const Calls &calls, unsigned car,
                                 const Values &v, std::string *note);
// What the host's game said to a set-up this game's player confirmed. A game that shows another's race never fits one,
// so its own would wait for good and its screen go back to the set-up from before (rva 0x2275170, 0x2253460), which the
// next confirm would then give the host. The car gets what the host's car has; changes made since the confirm stay.
std::optional<std::string> settle(Platform &p, uintptr_t sim, uintptr_t handlers, const Calls &calls, unsigned car,
                                  const Values &v, bool taken);

} // namespace f1m::car_setup
