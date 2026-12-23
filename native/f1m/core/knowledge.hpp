#pragma once
#include <array>
#include <cstdint>
#include <map>
#include <optional>
#include <string>
#include <string_view>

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

// The car's values in the session's weekend; none when one is not a number from 0 to 1.
std::optional<Values> read(Platform &p, uintptr_t sim, uintptr_t handlers, unsigned car);

// The host's side. Game thread.
class Sender {
public:
    // The frame's "knowledge", [{"car", "driver", "track", "confidence", "parts": [6]}], for another player's cars; empty when it is not due.
    std::string due(Platform &p, uintptr_t sim, uintptr_t handlers, const std::map<uint8_t, Controller> &driving, int64_t now_ms);

private:
    float second_ = 0;
    std::optional<int64_t> sent_ms_;
};

// Writes a host frame's "knowledge" into this game's own cars from a session's start on, and nothing of a car it has a bad
// value for or whose driver is another one here. How many cars changed; `why` says what kept one out.
unsigned show(Platform &p, uintptr_t sim, uintptr_t handlers, std::string_view frame_json, std::string *why);

} // namespace f1m::knowledge
