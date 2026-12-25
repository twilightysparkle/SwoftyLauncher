#pragma once
#include <array>
#include <cstdint>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "platform.hpp"

// Every car's stints on a guest's tyre history page, from the host's game. The game begins and ends a stint of practice or
// qualifying as a car leaves its garage or comes back (rva 0x22f8dd0), so a guest that joined later or jumped misses the
// ones before; in a race it goes by the laps its own sim finishes (rva 0x22fa980), which a guest's never does. The page is
// drawn with the game's own function for a stint. It goes to the page alone: no save takes it, and what a save does take
// (the car's tyre set, the laps, the plan's stints) is left alone. Offsets: Steam and Epic 1.11.0 alike, pinned by the rows
// race.puppet.stints*.
namespace f1m::stints {

// The race's screens, from the sim, and the sim they belong to; then a page entry per car, inline until there is a heap one.
inline constexpr uintptr_t VIEW = 0xa0d438, VIEW_SIM = 0xd0, ENTRIES = 0x1f8, ENTRIES_HEAP = 0x618, ENTRY_SIZE = 0x30;
// An entry: whether the car was out of its garage at the last look and the one before, then the stint the page is at: its
// number, two bytes a race uses, the lap it began with and, as a float, its time in minutes.
inline constexpr uintptr_t IS_OUT = 0x20, WAS_OUT = 0x21, STINT = 0x24;
inline constexpr unsigned STINT_SIZE = 8, MAX_STINTS = 24, MAX_LAP = 200, TYRE_TYPES = 5, MAX_STAGE = 10;
// A tracker that comes later than this into a session has not seen all of it.
inline constexpr unsigned FROM_THE_START = 5;

struct Stint {
    uint8_t type = 0;
    // The lap, as the page counts them, and the second it began and ended with.
    unsigned lap = 1, second = 0, end_lap = 1, end = 0;
    bool operator==(const Stint &) const = default;
};
struct Car {
    // Whether the last one still goes on.
    bool open = false;
    std::vector<Stint> stints;
    bool operator==(const Car &) const = default;
};

// The host's side. Game thread.
class Sender {
public:
    // Looks at the cars once a finished second, in every session of this game's own.
    void see(Platform &p, uintptr_t sim);
    // The frame's "stints": {"stage", "second", "cars": [[car, 1 while the last goes on, [type, lap, second, end lap, end
    // second]...]]}, whole in each frame, so that a room may leave any of them out. "" when a part of the session was not
    // seen.
    std::string due() const;

private:
    struct Seen {
        Car car;
        uint8_t set = 0;
    };
    uintptr_t sim_ = 0;
    unsigned second_ = 0;
    uint8_t stage_ = 0;
    bool whole_ = false;
    std::vector<Seen> cars_;
};

// The guest's side. Only called while the game shows the host's session. Game thread.
class Page {
public:
    void take(std::string_view frame_json);
    // Draws what the second on screen has reached and the page does not have. `draw` is the game's (screens, car, whether
    // the stint ends).
    void follow(Platform &p, uintptr_t sim, uintptr_t draw);
    void forget();
    // Why something is not drawn, once for each reason.
    std::string problem();
    unsigned drawn() const { return drawn_; }

private:
    struct Line {
        Car want;
        std::optional<Car> has;
        unsigned second = 0;
    };
    bool put(Platform &p, uintptr_t sim, uintptr_t view, uintptr_t entry, unsigned index, Line &line, uintptr_t draw);
    void bar(std::string why);

    uintptr_t sim_ = 0;
    unsigned host_second_ = 0, drawn_ = 0;
    uint8_t stage_ = 0;
    std::map<unsigned, Line> lines_;
    bool barred_ = false;
    std::string problem_, told_;
};

} // namespace f1m::stints
