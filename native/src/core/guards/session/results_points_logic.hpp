#pragma once
#include <atomic>
#include <cstdint>

namespace runtime::results_points {

constexpr size_t BLOCK_BYTES = 0x30;

inline bool missing(uint64_t record) { return record == 0; }

inline uint64_t record_to_read(uint64_t record, uint64_t empty) { return missing(record) ? empty : record; }

struct Tally {
    std::atomic<uint64_t> filled{0};

    bool first() { return filled.fetch_add(1, std::memory_order_relaxed) == 0; }
};

}
