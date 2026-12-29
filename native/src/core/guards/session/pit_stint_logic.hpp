#pragma once

#include <cstdint>

namespace runtime::pit_stint {

// The handler's compound index stays -1 for a stint row without a current_tyre value.
inline bool no_compound(uint64_t r13) { return static_cast<int32_t>(r13) < 0; }

// The strategy object's tyre lists, one pointer for each compound index.
constexpr uintptr_t LISTS_AT = 0x188;

enum class Skip : uint8_t { none, no_compound, no_list };

// `list` reads the tyre list pointer of a compound; it is not asked about a row that has none.
template <class List> Skip skip(uint64_t r13, List list)
{
    if (no_compound(r13))
        return Skip::no_compound;
    return list(static_cast<int32_t>(r13)) == 0 ? Skip::no_list : Skip::none;
}

// The strategy view model's stint records, a vector between these two pointers. A row numbered with the count is the
// one after the last stint, where the screen puts its add stint line.
constexpr uintptr_t STINTS_AT = 0x3d8;
constexpr uintptr_t STINTS_END_AT = 0x3e0;
constexpr uint64_t STINT_SIZE = 0x38;

inline int stint_count(uint64_t begin, uint64_t end) { return end < begin ? 0 : static_cast<int>((end - begin) / STINT_SIZE); }

}
