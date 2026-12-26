#pragma once

#include <atomic>
#include <cstdint>
#include <string_view>

namespace runtime::era {

// Whether the session being loaded is a Co-op career's. Each load sets it anew. The co-op list guard
// (guards/career/coop_list_guard.cpp) asks as the game reads the session's entrant list.
class CoopLoad {
public:
    void begin(std::string_view game_mode) { career = game_mode == "online_career"; }
    bool stops(uint64_t list) const { return career && !list; }

private:
    std::atomic<bool> career{false};
};

// The launcher reads the start of this line (packages/core/src/diagnostics/known_problems/coop_list.rs).
constexpr const char *COOP_STOP = "Co-op career load stopped: this PC does not have the career's list of cars. "
                                  "F1 25 closes now instead of crashing on it";

}
