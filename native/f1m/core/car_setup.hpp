#pragma once

#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>

#include "platform.hpp"

// All a car's set-up screen decides, as one order: fuel, tyre set, the five set-up values and the qualifying run plan.
// A guest's game works several of them out itself (the fuel of a run plan, a reverted set-up), so its own state after
// each change is what goes to the host's game, not the event's arguments. The game's own fuel and tyre handlers are no
// use there: they look the car up in the pre-session screen's table with no check for a car that is not in it.
namespace f1m::car_setup {

// From the car's stored set-up: where the values on the pre-session screen are, which that screen's sliders write.
inline constexpr uintptr_t SHOWN = 0xc04, STORED = 0x1d3c;
// RaceSimCar.
inline constexpr uintptr_t CAR_SETUP = 0xed0, CAR_PLAN = 0xf10;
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
};

// The compound of a tyre set of the car, from the race handlers' `this`.
std::optional<uint8_t> tyre_type(Platform &p, uintptr_t handlers, unsigned car, uint8_t id);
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
std::string dump(const Values &v);
std::optional<Values> parse(std::string_view args, std::string *why);

struct Calls {
    // The game's UpdateCarSetup and SubmitActiveSessionSetup handlers.
    uintptr_t update = 0, submit = 0;
};
// Gives the car the values and reads them back; why not, when they are not there.
std::optional<std::string> apply(Platform &p, uintptr_t sim, uintptr_t handlers, const Calls &calls, unsigned car,
                                 const Values &v);

} // namespace f1m::car_setup
