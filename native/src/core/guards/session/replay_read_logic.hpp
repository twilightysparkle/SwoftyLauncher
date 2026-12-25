#pragma once
#include "core/guards/session/replay_grid_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <string>

namespace runtime::replay_read {

constexpr uint32_t ENTRY = 0x120;
constexpr uint32_t RESULT = 0x68;
constexpr uintptr_t ENTRY_NAME = 8;
// The replay keeps every length in 16 bits and the largest holder class takes 0xffff bytes.
constexpr uint64_t STATE_MAX = 0xffff;

// How many bytes of state the game's delta loops write for `size` bytes of delta: a count of bytes to copy, a count of
// changed bytes and those bytes, over and over, the last run cut at the end of the delta.
inline uint64_t delta_bytes(const uint8_t *delta, uint64_t size)
{
    uint64_t at = 0, state = 0;
    while (at < size) {
        state += delta[at++];
        if (at >= size)
            break;
        const uint64_t run = delta[at++], left = size - at, changed = run < left ? run : left;
        state += changed;
        at += changed;
    }
    return state;
}

enum class Read { as_is, grow, leave_out };

// `room` is the distance between the holder's two buffers, 0 when they read out of order; the capacity stands in for it.
inline Read plan(uint64_t need, uint64_t room, uint64_t capacity)
{
    if (need <= (room ? room : capacity) && need <= STATE_MAX)
        return Read::as_is;
    return need <= STATE_MAX ? Read::grow : Read::leave_out;
}

inline void follow(uint64_t &pointer, const replay_grid::Moved &m)
{
    if (pointer == m.was + replay_grid::HEADER)
        pointer = m.now + replay_grid::HEADER;
    else if (pointer == m.was + replay_grid::HEADER + m.from.buf)
        pointer = m.now + replay_grid::HEADER + m.to.buf;
}

inline std::string grown_line(const std::string &recordable, uint64_t need, uint64_t room, uint64_t to)
{
    char buf[320];
    snprintf(buf, sizeof buf,
             "[replay] the replay being read holds %llu bytes of state for %s and its holder has room for %llu, so the holder "
             "grew to %llu",
             static_cast<unsigned long long>(need), recordable.empty() ? "?" : recordable.c_str(),
             static_cast<unsigned long long>(room), static_cast<unsigned long long>(to));
    return buf;
}

inline std::string left_out_line(const std::string &recordable, uint64_t need, uint64_t room)
{
    char buf[320];
    snprintf(buf, sizeof buf,
             "[replay] the replay being read holds %llu bytes of state for %s, its holder has room for %llu and no larger "
             "holder is to be had, so that state is read past and %s keeps its current one",
             static_cast<unsigned long long>(need), recordable.empty() ? "?" : recordable.c_str(),
             static_cast<unsigned long long>(room), recordable.empty() ? "it" : recordable.c_str());
    return buf;
}

}
