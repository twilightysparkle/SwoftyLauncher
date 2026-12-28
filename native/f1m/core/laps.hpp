#pragma once
#include <array>
#include <cstdint>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "platform.hpp"
#include "race.hpp"

// A race's finished laps and stops, from the host's game to the pages of the other players. The game adds a point to a car's lap graph with every lap its own sim finishes, and goes to the plan's next stint when that sim lets
// the car out of its box, so a guest's game, whose sim's step is skipped, does neither. Only what the pages show is
// written: the points and the stints of the player's own cars through the game's own functions for them, which leave the
// sim alone, and the stop count every car's block keeps for the standings. The rows race.puppet.laps*, race.puppet.stint* and race.puppet.stops pin the
// offsets for a build.
namespace f1m::laps {

// The race's screens, from the sim, and the sim they belong to.
inline constexpr uintptr_t VIEW = 0xa0d438, VIEW_SIM = 0xd0;
// A TArray per car with a row for each lap it finished, oldest first (rva 0x22fac3a), of every car. A session that was
// saved half-way has its lap graph made from them again (rva 0x22eae13).
inline constexpr uintptr_t ROWS = 0x908, ROW_SIZE = 0x3c, ROW_CAR = 0x0, ROW_LAP = 0x1, ROW_FUEL = 0x8, ROW_ERS = 0xf,
                           ROW_GEARBOX = 0x11, ROW_ENGINE = 0x15, ROW_TYRE = 0x17;
// The plans of the player's two cars, from the screens: a slot per seat with the car's number, then the plan of what the
// car has really done, its first. The plan has the stint the car is on and how many there are.
inline constexpr uintptr_t PLANS = 0x1b0, SLOT_SIZE = 0x250, SLOT_DONE = 0x8, SLOT_PLANS = 0x38, PLAN_STINT = 0x1,
                           PLAN_STINTS = 0x10;
inline constexpr int32_t MAX_STINTS = 15;
// The car's block: how often it stopped, and the tyre set it has on.
inline constexpr uintptr_t STOPS = 0x8f9, TYRE_SET = 0xef9;
// What a lap's fuel is counted from (rva 0x2259510): the car's fuel setting out of three tables, times its own factor.
inline constexpr uintptr_t FUEL_TABLES = 0xa0d448, FUEL_BASE = 0x5c, FUEL_BASE_STRIDE = 0x1e, FUEL_PARTS = 0x3dfc,
                           FUEL_MORE = 0x4854, FUEL_PARTS_STRIDE = 0x14, FUEL_FIELD = 0x4, CAR_DATA_ASSET = 0x1038,
                           ASSET_FUEL = 0x778, FUEL_WEIGHT = 0x40, CAR_FUEL = 0x74c;

// What the fuel for some laps is worked out from (rva 0x2259570), with the weight of the fuel itself; the laps of the race, from
// [sim + sim::SESSION]; and the kg to spare for the rest of them that the pages show, with whether there is one (rva 0x2307d9f).
inline constexpr uintptr_t FUEL_HEAVY = 0x30, RACE_LAPS = 0x5d5dc, SCREEN_LAPS = 0x5d5dd, CAR_SPARE = 0x7c8, CAR_SPARE_ON = 0x7cc;

inline constexpr unsigned MAX_LAPS = 120, OLDER = 7, DRAWN_AT_ONCE = 4, UNREAD_SECONDS = 10;
inline constexpr int64_t MAX_FUEL = 20000, MAX_BURN = 10000;

struct Need {
    // The session's, and those a race's set-up screen counts with: the game works them out on their own, the second as the
    // weekend begins (rva 0x2280d54, 0x22f3cb3).
    unsigned laps = 0, screen = 0;
    // For all of them, and for one as the set-up screen divides it (rva 0x22f5049).
    double kg = 0, lap = 0;
};
// The fuel the game works out for the whole race; none when it does not read, or outside a race.
std::optional<Need> need(Platform &p, uintptr_t sim, unsigned car);

struct Lap {
    // Whole percent.
    int64_t engine = 0, gearbox = 0, ers = 0, tyre = 0;
    // Hundredths of a kilogram.
    int64_t fuel = 0;
    bool operator==(const Lap &) const = default;
};
struct Stop {
    unsigned second = 0, lap = 0;
    uint8_t set = 0;
    bool operator==(const Stop &) const = default;
};

// The car's rows as the game keeps them; none when they do not read as expected, with `bad` set when one is there and has a
// value no lap has.
std::optional<std::vector<Lap>> finished(Platform &p, uintptr_t sim, unsigned car, bool *bad);

// The host's side. Game thread. The first bad value in a lap ends the sending for the rest of the session, for every car. A
// car whose laps or fuel use do not read is left out of that second, and ends it after UNREAD_SECONDS in a row.
class Sender {
public:
    // With each finished second of a race, the frame's "laps": {"stage", "second", "stops": [one number for each car of the
    // race], "cars": [{"car", "stops", "pits": [[second, lap, set]], "burn", "rows": [[lap from 0, engine, gearbox, ers,
    // tyre, fuel]]}]}, the cars being the other players'. The rows are the newest and OLDER of the ones before, in turn.
    // "pits" is shorter than "stops" when some were not seen.
    std::string due(Platform &p, uintptr_t sim, const std::map<uint8_t, Controller> &driving);
    // Why nothing more is sent in this session, once.
    std::string problem() { return std::exchange(problem_, {}); }

private:
    struct Car {
        std::optional<uint8_t> stops;
        std::vector<Stop> pits;
        unsigned turn = 0, unread = 0;
    };
    uintptr_t sim_ = 0;
    unsigned second_ = 0;
    bool stopped_ = false;
    std::string problem_;
    std::map<uint8_t, Car> cars_;
};

// The game's functions a guest's pages are drawn with.
struct Functions {
    // (screens, point *, laps finished), (plans, car, lap, tyre kind) and (plans, car, lap, tyre set, pace).
    uintptr_t point = 0, follow_plan = 0, next_stint = 0;
    bool all() const { return point && follow_plan && next_stint; }
};

// The guest's side: the stop count of every car, the rest for the player's own. Only called while the game shows the
// host's race. Game thread.
class Pages {
public:
    // Keeps what a host's frame has. The first one with a bad value ends it for the rest of the session: nothing of it is
    // kept, and nothing more is drawn.
    void take(Platform &p, uintptr_t sim, std::string_view frame_json);
    // Draws what the second on screen has reached and is not drawn yet. A lap waits for all before it, as each point also
    // draws the laps after it.
    // `saved` adds what the game's save of a running race takes: the stop counts, and the stints, whose plans it writes
    // from the same memory (rva 0x2235950, Save_PlayerStrategyStints). A lap's point only goes to the page: the save has
    // the laps from the ROWS (rva 0x22f0960) and the car's own graph (rva 0x2261b27), which this leaves alone.
    void follow(Platform &p, uintptr_t sim, uintptr_t handlers, const Functions &fn, bool saved);
    // Nothing of what came so far is shown any more: it was another race's.
    void forget() { start_over(0); }
    // Why something is not drawn, once for each reason.
    std::string problem();
    unsigned points() const { return points_; }
    unsigned stints() const { return stints_; }

private:
    struct Car {
        std::map<unsigned, Lap> laps;
        std::vector<Stop> pits;
        unsigned stops = 0, drawn = 0;
        float burn = 1;
    };
    struct Count {
        unsigned stops = 0, second = 0;
    };
    void count(Platform &p, uintptr_t sim);
    void draw(Platform &p, uintptr_t sim, uintptr_t view, unsigned index, Car &car, const Functions &fn);
    void stop(Platform &p, uintptr_t sim, uintptr_t view, uintptr_t handlers, unsigned index, Car &car, const Functions &fn);
    void start_over(uintptr_t sim);
    void bar(std::string why);

    uintptr_t sim_ = 0, view_ = 0;
    unsigned shown_ = 0, host_second_ = 0, points_ = 0, stints_ = 0;
    std::map<unsigned, Car> cars_;
    std::vector<Count> counts_;
    bool barred_ = false;
    std::string problem_, told_;
};

} // namespace f1m::laps
