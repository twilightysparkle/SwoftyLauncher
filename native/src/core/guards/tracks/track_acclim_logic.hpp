#pragma once

#include <cstddef>
#include <cstdint>

namespace runtime::track_acclim {

using Read = bool (*)(uint64_t address, void *out, size_t n, void *user);

// The programme's corner targets: a vector of 0x370-byte entries.
constexpr size_t TARGETS_BEGIN = 0x350;
constexpr size_t TARGETS_END = 0x358;

// The loader's stack slot for the mode's season, which the folder lookup takes in rsi, and the distance from the read
// of the mode to that lookup.
constexpr size_t SEASON_AT = 0x2a0;
constexpr size_t SEASON_BYTES = 16;
constexpr size_t FOLDER_LOOKUP_AT = 0x29ca2c2 - 0x29ca2a7;

// True when the Track Acclimatisation programme at `programme` has no targets: both ends of its target vector read and
// are equal. A programme whose vector can't be read runs the game's code. `begin` gets the vector's start for the line.
inline bool no_targets(uint64_t programme, Read read, void *user, uint64_t &begin)
{
    uint64_t end = 0;
    begin = 0;
    return read(programme + TARGETS_BEGIN, &begin, sizeof begin, user) && read(programme + TARGETS_END, &end, sizeof end, user) &&
           begin == end;
}

}
