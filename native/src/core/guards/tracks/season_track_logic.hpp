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

enum class Row { present, empty, past_end };

// What the tracks table (rows of 16 bytes by track id, `count` of them) has for `track`, `record` being the pointer its
// row holds. An id no loaded track has is an empty row below the highest id and past the end above it.
inline Row row_of(uint64_t track, uint64_t count, uint64_t record)
{
    if ((track & 0xff) >= count)
        return Row::past_end;
    return record ? Row::present : Row::empty;
}

// The track byte at the in-range site, where the game has already shifted it into a row offset.
inline uint64_t track_of_offset(uint64_t offset) { return (offset >> 4) & 0xff; }

enum class Fix { none, unanswered, filled };

template <typename Context, typename Zero> void fill(Context &c, uint64_t track, uint64_t no_track, Zero zero)
{
    c.rdi = no_track;
    zero(track);
}

// The past-the-end site: rdi becomes `no_track` and `zero` clears the event's stored byte, whether or not `tell` finds a
// listener that ends the join. Without one the player goes on with the first track in place of the host's.
template <typename Context, typename Tell, typename Zero> Fix fill_past_end(Context &c, uint64_t no_track, Tell tell, Zero zero)
{
    uint64_t track = c.r8 & 0xff;
    tell(uint32_t(track), uint32_t(c.rbp));
    fill(c, track, no_track, zero);
    return Fix::filled;
}

// The empty row site: only a row without a record is the guard's, and only when a listener ends the join. Otherwise the
// game's code runs unchanged.
template <typename Context, typename Tell, typename Zero> Fix fill_empty_row(Context &c, uint64_t no_track, Tell tell, Zero zero)
{
    uint64_t track = track_of_offset(c.r8);
    if (row_of(track, c.rdx, c.rdi) != Row::empty)
        return Fix::none;
    if (!tell(uint32_t(track), uint32_t(c.rbp)))
        return Fix::unanswered;
    fill(c, track, no_track, zero);
    return Fix::filled;
}

inline bool owns_track(uint64_t stored, uint64_t named) { return (stored & 0xff) == (named & 0xff); }

}
