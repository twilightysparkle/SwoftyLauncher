#pragma once

#include <array>
#include <cstdint>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "platform.hpp"
#include "race.hpp"

// A car's pending orders and what became of them. Each car has a 0x50-byte block at sim + sim::DRIVER_COMMANDS: the
// game's own order methods write a {changed, value} pair there and URaceSimManager's second step (rva 0x22725a0) takes
// every car's block in race order, whichever team the car is of.
namespace f1m::orders {

inline constexpr uintptr_t RETIRE = 0x11, PIT = 0x48, PIT_ON = 0x49, PIT_PARTS = 0x4a, PIT_TYRES = 0x4b, PIT_PENALTY = 0x4c,
                           TYRE = 0x34, FUEL = 0x38, FUEL_KG = 0x3c;
// RaceSimCar's EPitStopState: 0 none, 1 called in, from 2 (entering) on in the pits, 6 in the garage.
inline constexpr uintptr_t CAR_PIT_RUN = 0x8a8, CAR_PIT_REASON = 0x8a9;
inline constexpr uint8_t IN_PITS = 2, IN_BOX = 4, IN_GARAGE = 6, SET_UP = 9;
// The reason (PitLaneReason) of a car a red flag brought in (rva 0x2298184), which takes its orders where it stands.
inline constexpr uint8_t HELD_IN = 9;
// The release from the garage in the block: its changed flag and value.
inline constexpr uintptr_t RELEASE = 0x46, RELEASED = 0x47;
// Delegation in the block, which no screen of the game asks for, and the end of a run plan.
inline constexpr uintptr_t DELEGATED = 0x44, RUN_PLAN_STOP = 0x4d;
// The session's strategists, one per car: [[sim + STRATEGY] + STRATEGISTS][car], URaceSimCarAI. Its RaceSimCar, and who
// decides for the car: 0 its player, 2 the game (rva 0x225c4f0).
inline constexpr uintptr_t STRATEGY = 0xa0d438, STRATEGISTS = 0x130, AI_CAR = 0x28, AI_DECIDES = 0x9a;
inline constexpr uint8_t PLAYER_DECIDES = 0, GAME_DECIDES = 2;
// PitLaneReason: PitStop 0 .. QualifyingSetup 8.
inline constexpr uintptr_t MAX_PIT_REASON = 8;
// The handlers' own: the sim's clock at the last reply a driver gave to an order. The row race.cmd.driver_reply pins it.
inline constexpr uintptr_t LAST_REPLY = 0x80;

uintptr_t block(uintptr_t sim, unsigned car);
// Whether the car is of the team this game's player runs.
bool own_car(Platform &p, uintptr_t sim, unsigned car);
// Whether the car is known to be another team's; false as well when that does not read.
bool others_car(Platform &p, uintptr_t sim, unsigned car);
// Whether no session runs: the set-up and tyres then go to the weekend's stored set-up instead of the pending block.
bool before_session(Platform &p, uintptr_t sim);

// Why the game would ignore a pit call for the car, when it would.
std::optional<std::string> pit_refusal(Platform &p, uintptr_t sim, unsigned car);
// Why a stop or a call in would not be for now. The sim takes one only of a car on the road (rva 0x22727cc) and keeps any
// other, so a car that is in already would be called in again as soon as it is out.
std::optional<std::string> pit_call_refusal(Platform &p, uintptr_t sim, unsigned car);
// Takes back the car's pit call or stop as the game's own cancel does (rva 0x2275100), without its write to the player's
// panel, which is kept by seat and so would change the player's own car. Why not, when it did not.
std::optional<std::string> pit_cancel(Platform &p, uintptr_t sim, unsigned car);
// Lets another player's car out of its garage. The game's own release also turns off the run plan of its player's car in
// the same seat (rva 0x22baa70), so only the car's block is written.
std::optional<std::string> pit_release(Platform &p, uintptr_t sim, unsigned car);
// Ends the car's qualifying run plan as the game's own StopAutomaticMode does (rva 0x228cbf0), without its write to the
// player's panel, which is kept by seat.
std::optional<std::string> run_plan_stop(Platform &p, uintptr_t sim, unsigned car);
// Why the order did not reach the car, read from the block after its handler ran, when it did not. An order the block
// does not show is not judged.
std::optional<std::string> not_taken(Platform &p, uintptr_t sim, unsigned car, std::string_view command, uint8_t value);

// While it lives, no driver answers an order over the host's radio. The game's handlers queue the driver's reply before
// they set the mode (rva 0x22386e0), whosever car it is, unless too little of the session has gone by since the last one,
// whose time they keep. That time is as it was afterwards, so the player's own drivers answer as if nothing had been
// ordered. Game thread.
class NoReply {
public:
    // Does nothing without the handlers.
    NoReply(Platform &p, uintptr_t handlers);
    ~NoReply();
    NoReply(const NoReply &) = delete;
    NoReply &operator=(const NoReply &) = delete;

private:
    Platform &p_;
    uintptr_t at_ = 0;
    float last_ = 0;
};

// Keeps the game's AI off the cars of a player in the room and gives it those of a player who is gone, in the session
// that runs. Only who decides changes: the car's controller stays the game's, as 1 or 2 there means the seats of this
// game's own player, whose panel records the car would then share (rva 0x22728ec).
class Drivers {
public:
    // A new session's cars: none was set yet.
    void session() { cars_.clear(); }
    // Sets every car whose decisions are not with whom the map says, by career team. No car changes until the session
    // itself says which team each is of. How many it changed.
    unsigned keep(Platform &p, uintptr_t sim, const std::map<int64_t, Controller> &who);
    // The same for one car that a player in the room drives, while the game still builds the session. Whether it is
    // that player's now.
    bool take(Platform &p, uintptr_t sim, const std::map<int64_t, Controller> &who, unsigned car);

private:
    std::set<unsigned> cars_;
};

// Shows on a guest's screen what the host's game did with its orders: the values its own block holds for its own cars,
// which the race screen reads, against the host's. A value just asked for stays until the host's game has it, or for
// PATIENCE of the host's seconds.
class Echo {
public:
    static constexpr unsigned PATIENCE = 4;
    // The host's seconds a car just sent out may still stand in its garage, before it is taken as not sent out.
    static constexpr unsigned RELEASE_PATIENCE = 60;
    // Takes the host's race.read frame, once per second of the host's. How many values it changed.
    unsigned show(Platform &p, uintptr_t sim, std::string_view frame_json);
    void clear() { asked_.clear(); }

private:
    // Ends the release of a car the host's game shows out of the pits, as the sim's step does (rva 0x22980bd), which a
    // guest's game skips. While it is on, the race screen shows the car in its garage as leaving, without the buttons
    // that set it up or send it out (rva 0x21f2d70).
    // At once for one the host's room refused (`release_refused` of the car in the frame).
    bool end_release(Platform &p, uintptr_t sim, unsigned car, bool refused);

    // Per car and value offset: the seconds the host's game has shown another value.
    std::map<std::pair<unsigned, uintptr_t>, unsigned> asked_;
};

} // namespace f1m::orders
