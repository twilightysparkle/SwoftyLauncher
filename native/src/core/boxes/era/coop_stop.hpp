#pragma once

#include <atomic>
#include <cstdint>
#include <string_view>

namespace runtime::era {

// The session being loaded is a Co-op career's or not. Each load sets it anew. The co-op list guard
// (guards/career/coop_list_guard.cpp) asks as the game reads the session's entrant list, which faults without one in
// every mode.
class CoopLoad {
public:
    void begin(std::string_view game_mode) { career = game_mode == "online_career"; }
    // Why the load ends at this read of `list`, or null while it goes on.
    const char *stops(uint64_t list) const;

private:
    std::atomic<bool> career{false};
};

// The launcher reads the start of these lines (packages/core/src/diagnostics/known_problems/coop_list.rs).
constexpr const char *COOP_STOP = "Co-op career load stopped: this PC does not have the career's list of cars. "
                                  "F1 25 closes now instead of crashing on it";
constexpr const char *LIST_STOP = "Entrant list load stopped: this PC does not have the session's list of cars. In a "
                                  "multiplayer room the host should close F1 25 and start it again from the room. F1 25 "
                                  "closes now instead of crashing on it";

inline const char *CoopLoad::stops(uint64_t list) const
{
    if (list)
        return nullptr;
    return career ? COOP_STOP : LIST_STOP;
}

}
