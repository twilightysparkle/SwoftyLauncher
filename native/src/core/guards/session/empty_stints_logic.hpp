#pragma once

#include <cstdint>
#include <cstring>

namespace runtime::empty_stints {

constexpr uint64_t WORKING_BEGIN = 0xd0;
constexpr uint64_t WORKING_END = 0xd8;
constexpr uint64_t CAR_INDEX = 0xc4;

inline bool no_stints(const void *strategy)
{
    if (!strategy)
        return false;
    const auto *at = static_cast<const uint8_t *>(strategy);
    uint64_t begin = 0, end = 0;
    std::memcpy(&begin, at + WORKING_BEGIN, sizeof begin);
    std::memcpy(&end, at + WORKING_END, sizeof end);
    return begin == end;
}

inline uint8_t car_of(const void *strategy) { return static_cast<const uint8_t *>(strategy)[CAR_INDEX]; }

}
