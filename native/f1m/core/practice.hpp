#pragma once
#include <cstdint>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "platform.hpp"

// race.control practice_drivers: who drives the first practice in a room. When the game sets that session up it lets
// chance put a young driver in a seat of every team but the one its own player runs (rva 0x22dd270, Steam 1.11.0), so
// the games of a room each come to their own line-up.
namespace f1m::practice {

// The weekend manager: its sim, the session's state, the dice (FRandomStream*), and the team it leaves alone.
inline constexpr uintptr_t MANAGER_STATE = 0x190, MANAGER_DICE = 0x198, MANAGER_OWN_TEAM = 0x1c0, DICE_SEED = 4;
// The value of the state's car_setup::STAGE in the first practice.
inline constexpr uint8_t FIRST_PRACTICE = 0;
// A car: its driver's place in the state's driver table, whose rows start with the driver's id.
inline constexpr uintptr_t CAR_DRIVER = 0x805, STATE_DRIVERS = 0x7d8, STATE_DRIVER_COUNT = 0x5d4d8, DRIVER_ROW = 0xb40;

struct Choice {
    // The teams a player of the room runs: chance never picks for them.
    std::set<int64_t> teams;
    // The same text in every game of the room: with the track and the team it makes the dice of the other teams.
    std::string seed;
};

// {"teams": [id, ...], "seed": "<text>"}, or null for the game's own way; nothing and `why` when it is neither.
std::optional<std::optional<Choice>> parse(std::string_view json, std::string *why);

// The dice a team's pick starts from: the same for the same text, track and team, and never 0.
uint32_t dice(std::string_view seed, uint8_t track, int64_t team);

// What one team's pick changed, put back by finish.
struct Held {
    int64_t team = -1;
    bool kept = false;
    uintptr_t own_at = 0, dice_at = 0;
    uint8_t own = 0;
    uint32_t dice = 0;
};

// Before the game's pick for the team at `index`: a player's team is made the one the game leaves alone, another gets
// the room's dice. Empty when this isn't a first practice or something doesn't read.
Held begin(Platform &p, uintptr_t manager, uint8_t index, const Choice &choice);
void finish(Platform &p, const Held &held);

// The id of the driver in `car`; -1 when it doesn't read.
int64_t driver(Platform &p, uintptr_t manager, uintptr_t car);

// race.control line_up and the order car_driver: who sits in each car, as the player's own pick on the first practice's
// set-up screen does it (CarDriverLoadoutUpdated, rva 0x2233e90), for any team.
// A driver past the table's first rows, which the game keeps in a second block.
inline constexpr uint8_t FIRST_ROWS = 0x84;
inline constexpr uintptr_t STATE_MORE_DRIVERS = 0x5d530, STATE_MORE_COUNT = 0x5d538;
// The command handlers' career database.
inline constexpr uintptr_t HANDLER_DB = 0x30;

// Car index and driver id.
using Seat = std::pair<unsigned, int64_t>;
// {"cars": [[car, driver id], ...]}: no car and no driver twice; nothing and `why` when it is something else.
std::optional<std::vector<Seat>> parse_line_up(std::string_view json, std::string *why);
// {"driver": id}.
std::optional<int64_t> parse_driver(std::string_view json, std::string *why);

// The id of the driver in the sim's car at that index; -1 when it doesn't read.
int64_t seated(Platform &p, uintptr_t sim, unsigned car);
// Whether the session's driver table has the driver.
bool known(Platform &p, uintptr_t sim, int64_t driver);
// The sim index of the car in seat 1 or 2 of the team this game's player runs.
std::optional<unsigned> own_seat(Platform &p, uintptr_t sim, int64_t seat);
// Whether the first practice is set up and has not started: the game lets no one change seats after that.
bool open(Platform &p, uintptr_t sim);
// The two functions of the game the pick calls: into the career, and into the sim.
struct Calls {
    uintptr_t assign = 0, seat = 0;
};
// Puts the drivers into their cars, in the career and in the sim, and leaves the cars that have theirs. Why not, when
// one is not in its car after it.
std::optional<std::string> put(Platform &p, uintptr_t sim, uintptr_t handlers, const Calls &calls,
                               const std::vector<Seat> &seats);

} // namespace f1m::practice
