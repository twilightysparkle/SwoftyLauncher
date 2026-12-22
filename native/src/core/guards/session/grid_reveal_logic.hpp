#pragma once
#include <atomic>
#include <cstdint>

namespace runtime::grid_reveal {

constexpr uint64_t NAMED_TEAMS = 12;

inline bool past_names(uint64_t index) { return index >= NAMED_TEAMS; }

inline uint64_t loop_exit(uint64_t site, int32_t jge_rel) { return site + uint64_t(int64_t(jge_rel)); }

struct Tally {
    std::atomic<uint64_t> cut{0};

    bool first() { return cut.fetch_add(1, std::memory_order_relaxed) == 0; }
};

}
