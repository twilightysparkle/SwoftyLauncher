#pragma once

#include <cstdint>

namespace runtime::track_space_gap {

constexpr int LOG_FIRST = 4;
constexpr uintptr_t GRID = 0x8;

// The volume to measure in: the game's own, else the one nearest the position, else none (0).
template <class Nearest> uint64_t volume_for(uint64_t volume, uint64_t grid, uint64_t position, Nearest nearest)
{
    if (volume)
        return volume;
    return grid && position ? nearest(grid, position) : 0;
}

}
