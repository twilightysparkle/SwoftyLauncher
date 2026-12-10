#pragma once

#include <cstdint>

namespace runtime::trackinfo_count {

// The entries of the track information module's car arrays (+0x50, +0x150, +0x1d0).
constexpr uint32_t SLOTS = 32;

// How many of `count` vehicles the module's fill may write: all of them up to SLOTS.
constexpr uint32_t fill_count(uint64_t count) { return count > SLOTS ? SLOTS : uint32_t(count); }

}
