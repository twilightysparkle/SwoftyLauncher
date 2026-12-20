#pragma once
#include <atomic>
#include <cstdint>
#include <cstring>

namespace runtime::ai_behaviour_cell {

inline bool missing(const void *cell)
{
    uint64_t record = 0;
    if (!cell)
        return true;
    std::memcpy(&record, cell, sizeof record);
    return record == 0;
}

inline uint64_t zero_branch(uint64_t site, const uint8_t *je)
{
    if (je[0] != 0x0f || je[1] != 0x84)
        return 0;
    int32_t rel = 0;
    std::memcpy(&rel, je + 2, sizeof rel);
    return site + 7 + 6 + static_cast<int64_t>(rel);
}

struct Tally {
    std::atomic<uint64_t> skipped{0};

    bool first() { return skipped.fetch_add(1, std::memory_order_relaxed) == 0; }
};

}
