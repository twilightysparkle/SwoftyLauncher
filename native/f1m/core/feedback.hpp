#pragma once
#include <array>
#include <cstdint>
#include <map>
#include <optional>
#include <string>
#include <string_view>

#include "knowledge.hpp"
#include "platform.hpp"
#include "race.hpp"

// What each car's driver has said of its set-up: he speaks of one of five effects after the other, and with each its zone
// on the set-up screen narrows. The game counts it with the seconds its own sim commits (rva 0x2264aa0), like a practice's
// knowledge (knowledge.hpp), so a guest's game never gets any. The host's game counts it for every car on track and waits
// for no player: its frames carry another player's cars', and the guest's game writes its own cars'. The set-up a driver
// looks for is never read or sent: the host sends the zones, and the scores of the effects he has spoken of as the whole
// percent the screen has. Offsets from the car's block, pinned by the rows race.puppet.feedback*.
namespace f1m::feedback {

inline constexpr size_t EFFECTS = 5;
// The set-ups the car has had this weekend, INLINE of them in the block itself and more on the heap: 0x54 bytes each, with
// the five set-up values, the score of all five effects together, their mean so far, and each one's own.
inline constexpr uintptr_t RECORDS = 0x138, HEAP = 0xbb8, COUNT = 0xbc0, CURRENT = 0xbc8, BEST = 0xbcc;
inline constexpr uintptr_t RECORD_SIZE = 0x54, TOTAL = 0x30, MEAN = 0x34, SCORES = 0x38;
inline constexpr int32_t INLINE = 32, MAX_RECORDS = 512;
// The place in the order of the effect he speaks of next, the order (a TArray of bytes), and how many are left for this set-up.
inline constexpr uintptr_t NEXT = 0xc64, ORDER = 0xc68, ORDER_COUNT = 0xc70, LEFT = 0xc78;
inline constexpr uintptr_t LEAST = 0xcc0, MOST = 0xcdc;
// The newest set-up's share of the confidence: MEAN times a weight of the block's data asset (rva 0x2266a08).
inline constexpr uintptr_t SHARE = 0xa8, WEIGHT = 0x34;

struct Record {
    // In knowledge::WHOLE, which tells two set-ups apart as the game does (rva 0x2262fc0).
    std::array<int64_t, EFFECTS> setup{};
    // In percent. No total before he has spoken of all five.
    std::array<int64_t, EFFECTS> scores{};
    int64_t total = 0;
    bool operator==(const Record &) const = default;
};

struct Values {
    int64_t driver = 0;
    int64_t left = 0;
    std::array<int64_t, EFFECTS> order{}, least{}, most{};
    Record current;
    std::optional<Record> best;
    bool operator==(const Values &) const = default;
};

// The host's side. Game thread. The first value that is not as expected ends the sending for the rest of the session.
class Sender {
public:
    // The frame's "feedback", [{"car", "driver", "left", "order": [5], "least": [5], "most": [5], "setup": [5], "scores": [5],
    // "total", "best": {"setup", "scores", "total"} | null}], for another player's cars; empty when it is not due.
    std::string due(Platform &p, uintptr_t sim, uintptr_t handlers, const std::map<uint8_t, Controller> &driving, int64_t now_ms);
    // Why nothing more is sent in this session, once.
    std::string problem() { return pace_.problem(); }

private:
    knowledge::Pace pace_;
};

// Writes a host frame's "feedback" into this game's own cars. A car whose newest set-up or driver is not the one the host's
// has is left as it is: the set-up its player has just confirmed is still being fitted there. The whole frame is looked at
// first, and one with anything bad in it writes nothing.
knowledge::Shown show(Platform &p, uintptr_t sim, uintptr_t handlers, std::string_view frame_json);

} // namespace f1m::feedback
