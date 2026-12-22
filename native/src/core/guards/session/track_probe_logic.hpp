#pragma once
#include <atomic>
#include <cstdint>

namespace runtime::track_probe {

inline bool missing(uint64_t index, uintptr_t begin, uintptr_t end)
{
    if (!begin || end < begin || index >= (end - begin) / sizeof(uintptr_t))
        return true;
    return !reinterpret_cast<const uintptr_t *>(begin)[index];
}

inline uint64_t empty_exit(uint64_t site, int32_t je_rel) { return site - 0x15 + uint64_t(int64_t(je_rel)); }

struct Tally {
    std::atomic<uint64_t> skipped{0};

    bool first() { return skipped.fetch_add(1, std::memory_order_relaxed) == 0; }
};

}
