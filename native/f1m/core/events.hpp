#pragma once
#include <array>
#include <cstdint>
#include <deque>
#include <functional>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "platform.hpp"

// What happens in the host's race besides its recording: flags, crashes, stops. The game's sim stores each such event with
// its second and hands it on once, when the race on screen gets there, to RaceSimNotificationsManager's
// ProcessRaceSimEvent (rva 0x22b7d30). A guest's sim computes nothing and so has none. The host's frames carry those of a
// checked list, and the guest's core hands each out once, when its own race has reached that second. Nothing here calls
// into the game: what an event is used for is up to who asked for it (Live::on_host_event).
namespace f1m::events {

// The event as the game hands it over, 16 bytes.
inline constexpr uintptr_t DATA = 0x0, TYPE = 0xb, CAR = 0xc, OTHER = 0xd;
inline constexpr size_t EVENT_SIZE = 16;
inline constexpr uint8_t NO_CAR = 0xff;
// Damage to a car's body. Other damage has its level in the event's data; for this one the game reads it from the car
// (rva 0x2259d70), which a guest's sim doesn't damage: the row race.puppet.events_level pins where.
inline constexpr uint8_t BODY_DAMAGE = 0x20, MAX_LEVEL = 3;
inline constexpr uintptr_t CAR_LEVELS = 0x9c8;
// How long the host repeats an event, and how late a guest still takes it, in seconds of the race.
inline constexpr int64_t KEPT_SECONDS = 5;
inline constexpr size_t MAX_EVENTS = 32, MAX_WAITING = 64, MAX_RUNS = 8;

struct Event {
    // Counts up from 1 within a run.
    int64_t number = 0;
    int64_t second = 0;
    uint8_t type = 0, car = NO_CAR, other = NO_CAR;
    uint64_t data = 0;
    // The level the host's car has, for BODY_DAMAGE.
    std::optional<uint8_t> level;
    bool operator==(const Event &) const = default;
};

// Where the sim keeps the level of the part that BODY_DAMAGE names: the sidepods and engine cover, or the chassis.
uintptr_t level_at(uintptr_t sim, const Event &e);

// The event as the game has it.
std::array<uint8_t, EVENT_SIZE> raw_of(const Event &e);

// Whether the event goes to a guest at all.
bool allowed(uint8_t type);
// Whether it is of interest only to the car's own player.
bool private_to_car(uint8_t type);
// What goes first when there are too many: 0 for the whole race's, 1 for a crash or a retirement of a player's car, 2 for
// what else a player's car does, 3 for the rest with a message, 4 for what only makes a replay.
unsigned rank(uint8_t type, bool players_car);

// RaceSimNotificationsManager: the sim whose messages it shows.
inline constexpr uintptr_t MANAGER_SIM = 0x440;
// The pause layer a message holds or slows the race with until it is answered (rva 0x22bb760).
inline constexpr uint8_t MESSAGE_LAYER = 3;

// The most messages a guest's game is given in a second and after a jump, whatever the host sends.
inline constexpr unsigned MAX_MESSAGES = 16;

// Whether a guest's game is given the event for its messages. Its own session's
// start it has already told, and what only makes a replay has none.
bool has_message(uint8_t type);
// Has this game make its messages of the event, as if its own sim had it: the row race.puppet.events with the manager,
// which writes only into the manager and the page (rva 0x22b7d30). For BODY_DAMAGE the car has the host's level during the
// call and its own again after it. "" or why not.
std::string show(Platform &p, uintptr_t row, uintptr_t manager, uintptr_t sim, const Event &e);

// The host's side. Game thread.
class Sender {
public:
    // The game hands on the event at `at`; `player` says whether a car is another player's.
    void saw(Platform &p, uintptr_t sim, uintptr_t at, const std::function<bool(uint8_t)> &player);
    // The frame's "events", {"run", "list": [[number, second, type, car, other, data low, data high], ...]},
    // with the level behind them for BODY_DAMAGE; empty when there
    // are none.
    std::string due(Platform &p, uintptr_t sim);

private:
    struct Kept {
        Event event;
        unsigned rank;
    };
    std::optional<int64_t> now(Platform &p, uintptr_t sim);

    int64_t run_ = 0, last_ = 0, second_ = 0;
    std::deque<Kept> kept_;
};

// The guest's race went from `from` to `to`, and the host's seconds between them never went in.
struct Jump {
    int64_t from = 0, to = 0;
};

// An event whose second the guest's race has reached. `told`: it is one of those the game's messages have room for.
// `shown`: its second went in, so a replay of it has something to show.
struct Reached {
    Event event;
    bool told = false, shown = true;
};

// The guest's side. Game thread.
class Receiver {
public:
    // Takes a host frame's "events", all of them or, when one is not as expected, none (`why` says it). `shown` is the
    // second this game's race has reached.
    void take(Platform &p, uintptr_t sim, std::string_view frame_json, int64_t shown, std::string *why);
    // The events whose second is reached and which were not handed out before, oldest first. Those more than KEPT_SECONDS
    // old are left out, but after a jump the ones that still hold are not: the red flag or the safety car that is out, the
    // end of one that was out before the jump, the chequered flag, and what became of a car of the player's own. When
    // `room` is less than there are messages, those go first, then by rank, then the newest.
    std::vector<Reached> reached(int64_t shown, std::optional<Jump> jump = {}, unsigned room = MAX_MESSAGES);
    size_t waiting() const { return waiting_.size(); }

private:
    struct Waiting {
        Event event;
        // It is of a car of the player's own.
        bool own = false;
    };
    static bool holds(const std::vector<Waiting> &all, size_t i);

    int64_t run_ = 0, last_ = 0;
    std::deque<int64_t> old_runs_;
    std::deque<Waiting> waiting_;
};

} // namespace f1m::events
