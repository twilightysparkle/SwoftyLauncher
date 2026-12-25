#pragma once
#include <array>
#include <cstdint>
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

#include <swofty/json.hpp>

#include "platform.hpp"
#include "race.hpp"

// What a practice has taught each car: how well its driver knows the track and the car's six parts, and how sure the
// driver is of the set-up. The game counts it
// with each second its own sim commits (rva 0x2264aa0), so a guest's game, whose sim's step is skipped, stays where it
// was. The host's game counts it for every car; its frames carry another player's cars' and the guest's game writes its
// own cars'. Offsets from the car's block in the weekend (setup::block without its IN_BLOCK); the rows
// race.puppet.knowledge and race.puppet.knowledge_* pin them for a build.
namespace f1m::knowledge {

inline constexpr uintptr_t TRACK = 0x130, PARTS = 0xd0, PART_STRIDE = 0x10, CONFIDENCE = 0x9c;
// Each one's share of the set-up confidence, as the game works it out (rva 0x2266990): TRACK times a weight, and the
// mean of the parts times another. The weights are in the block's data asset.
inline constexpr uintptr_t TRACK_SHARE = 0xac, PARTS_SHARE = 0xb0, DATA = 0x2118, TRACK_WEIGHT = 0x38, PARTS_WEIGHT = 0x3c;
// Set for the set-up screen to be filled again on the weekend's next tick (rva 0x22fa3b4), which clears it.
inline constexpr uintptr_t CHANGED = 0xd48;
// The game keeps the track's value a second time, per driver, in the car's team (rva 0x22d2970), and reads it back from
// there when the car gets another driver (rva 0x22515b0) and when the block is set up (rva 0x225c1b6). A team has a
// place for each of its two race drivers and for each of ten reserve drivers, who are numbered after the race drivers.
inline constexpr uintptr_t TEAM = 0x2110, DRIVER_TRACK = 0x4250, DRIVER = 0x1d58, RESERVE = 0x55;
inline constexpr uint32_t RESERVES_FROM = 22, RESERVES_PER_TEAM = 10, MAX_DRIVER = 0xff;
inline constexpr size_t PART_COUNT = 6;
// On the wire a value is a whole number from 0 to WHOLE.
inline constexpr int64_t WHOLE = 10000;
inline constexpr float MAX_WEIGHT = 100;
inline constexpr int64_t INTERVAL_MS = 5000;

struct Values {
    // The driver the values are of: his number in the weekend, the same in every game of the career.
    int64_t driver = 0;
    int64_t track = 0;
    int64_t confidence = 0;
    std::array<int64_t, PART_COUNT> parts{};
    bool operator==(const Values &) const = default;
};

// The car's block in the weekend that runs `sim`; 0 when there is none.
uintptr_t block_of(Platform &p, uintptr_t sim, uintptr_t handlers, unsigned car);
// A float from 0 to 1; nothing when it is anything else.
std::optional<float> share_at(Platform &p, uintptr_t at);

// When a host sends: every INTERVAL_MS, with a session's last second, and no more in a session once stopped.
class Pace {
public:
    bool due(Platform &p, uintptr_t sim, int64_t now_ms);
    void stop(std::string why)
    {
        stopped_ = true;
        problem_ = std::move(why);
    }
    std::string problem() { return std::exchange(problem_, {}); }

private:
    uintptr_t sim_ = 0;
    float second_ = 0, seen_ = 0;
    bool stopped_ = false;
    std::string problem_;
    std::optional<int64_t> sent_ms_;
};

// The host's side. Game thread. The first value that is not a number from 0 to 1 ends the sending for the rest of the
// session, for every car.
class Sender {
public:
    // The frame's "knowledge", [{"car", "driver", "track", "confidence", "parts": [6]}], for another player's cars; empty when it is not due.
    std::string due(Platform &p, uintptr_t sim, uintptr_t handlers, const std::map<uint8_t, Controller> &driving, int64_t now_ms);
    // Why nothing more is sent in this session, once.
    std::string problem() { return pace_.problem(); }

private:
    Pace pace_;
};

struct Shown {
    // How many cars changed.
    unsigned changed = 0;
    // What kept a car's values out for now.
    std::string why;
    // The value or place that is not as expected; no more of this session's may be shown.
    std::string bad;
};

// Goes through the cars of the list `key` of a host's frame, from a session's start on, up to the first bad one. `see` gets
// each with its block in this game's weekend, 0 when it is not this game's own car or has none, and says what is bad about it.
using See = std::function<std::string(const swofty::json::Value &car, uintptr_t block, unsigned index, Shown *shown)>;
Shown own_cars(Platform &p, uintptr_t sim, uintptr_t handlers, std::string_view frame_json, const char *key, const See &see);

// Writes a host frame's "knowledge" into this game's own cars from a session's start on, but not those of a driver who is
// not in the car here. The whole frame is looked at first, and one with anything bad in it writes nothing. With
// `host_sets_up`, a car whose confirmed set-up the host has not answered yet keeps the confidence this game worked out:
// the host's is still that of the set-up before.
Shown show(Platform &p, uintptr_t sim, uintptr_t handlers, std::string_view frame_json, bool host_sets_up);

} // namespace f1m::knowledge
