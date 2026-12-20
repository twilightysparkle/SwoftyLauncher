#pragma once

#include <cstdint>

namespace runtime::season_track {

constexpr uintptr_t EVENTS_BEGIN = 0x288;
constexpr uintptr_t EVENTS_END = 0x290;
constexpr uintptr_t EVENT_TRACK = 0x278;
constexpr uint64_t MAX_EVENTS = 4096;

inline bool event_slot(uint64_t begin, uint64_t end, uint64_t index, uint64_t &slot)
{
    if (!begin || end < begin || (end - begin) % 8 || (end - begin) / 8 > MAX_EVENTS || index >= (end - begin) / 8)
        return false;
    slot = begin + index * 8;
    return true;
}

inline bool owns_track(uint64_t stored, uint64_t named) { return (stored & 0xff) == (named & 0xff); }

}
