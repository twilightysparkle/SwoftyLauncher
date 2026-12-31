#pragma once

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>

namespace runtime::leverage_event {

constexpr uint64_t ENTRY_LOW = 0x50;
constexpr uint64_t ENTRY_HIGH = 0x52;
constexpr size_t MAX_ENTRIES = 4096;
constexpr uintptr_t RESUME = 0x76;
constexpr uint8_t RESUME_CODE[] = {0x48, 0x89, 0x54, 0x24, 0x38, 0x48, 0x8b, 0x4c, 0x24, 0x28, 0x48, 0x8b,
                                   0x01, 0xff, 0x50, 0x38, 0x90, 0x48, 0x83, 0xc4, 0x48, 0x5f, 0x5e, 0xc3};
constexpr int LOG_LIMIT = 3;

inline bool resume_matches(const uint8_t *code) { return std::memcmp(code, RESUME_CODE, sizeof RESUME_CODE) == 0; }

struct Search {
    size_t read = 0;
    bool found = false;
};

template <class Mem> Search find(Mem &mem, uint64_t list, uint32_t key)
{
    Search out;
    if (!list)
        return out;
    for (size_t i = 0; i < MAX_ENTRIES; i++) {
        uint64_t entry = 0;
        uint8_t low = 0;
        uint16_t high = 0;
        if (!mem.u64(list + i * 8, entry) || !entry || !mem.u8(entry + ENTRY_LOW, low) || !mem.u16(entry + ENTRY_HIGH, high))
            return out;
        out.read = i + 1;
        if (high == static_cast<uint16_t>(key >> 16) && low == static_cast<uint8_t>(key)) {
            out.found = true;
            return out;
        }
    }
    return out;
}

inline std::string skipped(uint32_t key, size_t read)
{
    char out[256];
    snprintf(out, sizeof out,
             "leverage: driver %08x is not among the %zu entrant(s) the career's list holds; the leverage pass skips the "
             "entry instead of reading past the list's end",
             key, read);
    return out;
}

struct Tally {
    std::atomic<int> skipped{0};

    bool first() { return skipped.fetch_add(1, std::memory_order_relaxed) < LOG_LIMIT; }
};

}
