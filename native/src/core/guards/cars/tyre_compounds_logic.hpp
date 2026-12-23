#pragma once
#include <array>
#include <cstddef>
#include <cstdint>

// The dry compounds a car's own compound class is built with, as the tyre compounds guard sees them right before the
// game fills a slot table (Live_TyreSlots_Build_Thunk). The game narrows each dry option (0 softer, 1 medium, 2 harder)
// that holds several compounds to the one the session's TrackDataTrack names (three pointers at +0x48, each to a
// compound whose first byte is its id). A compound the class does not hold leaves the option without a slot.
// choose() keeps every compound the class holds. For the others it takes the ones the same track has in a TrackDataSet
// of the class's own setup modes and season, which is what a session of that class runs there, and leaves an option
// null when no such set names a compound the option holds: the game then uses the option's first compound.

namespace runtime::tyre_compounds {

constexpr std::size_t DRY = 3;
constexpr uint64_t CLASS_MODES = 0x158, CLASS_SEASONS = 0x15c;
constexpr uint64_t CLASS_PHYSICAL_BEGIN = 0x190, CLASS_PHYSICAL_END = 0x198, CLASS_OPTIONS = 0x1a8;
constexpr uint64_t PHYSICAL_STRIDE = 0x10;
constexpr uint64_t TRACK_COMPOUNDS = 0x48, TRACK_RECORD = 0x0, RECORD_INDEX = 0x1;
constexpr uint64_t SYSTEM_SETS_BEGIN = 0x68, SYSTEM_SETS_END = 0x70, SET_STRIDE = 0x30;
constexpr uint64_t SET_TRACKS_BEGIN = 0x08, SET_TRACKS_END = 0x10, SET_MODES = 0x20, SET_SEASONS = 0x24, SET_FORMATS = 0x28;
constexpr uint64_t TRACK_STRIDE = 0x10, TRACK_AT = 0x08;
constexpr uint64_t MAX_COMPOUNDS = 32, MAX_SETS = 256, MAX_TRACKS = 256;

using Read = bool (*)(uint64_t address, void *out, std::size_t n, void *user);
using Compounds = std::array<uint64_t, DRY>;

struct Choice {
    uint32_t dropped = 0;
    uint32_t replaced = 0;
    Compounds compounds{};
};

template <class T> bool get(Read read, void *user, uint64_t at, T &out) { return at && read(at, &out, sizeof out, user); }

inline bool several(uint32_t mask) { return (mask & (mask - 1)) != 0; }

inline bool class_holds(uint64_t cls, uint8_t id, Read read, void *user, bool &holds)
{
    uint64_t at = 0, end = 0;
    if (!get(read, user, cls + CLASS_PHYSICAL_BEGIN, at) || !get(read, user, cls + CLASS_PHYSICAL_END, end) || end < at ||
        (end - at) / PHYSICAL_STRIDE > MAX_COMPOUNDS)
        return false;
    holds = false;
    for (; at != end; at += PHYSICAL_STRIDE) {
        uint64_t compound = 0;
        uint32_t own = 0;
        if (!get(read, user, at, compound) || !get(read, user, compound, own))
            return false;
        holds = holds || (own & 0x1f) == (id & 0x1f);
    }
    return true;
}

// The track at `index` of a set, else its first one, as the game's own lookup picks it.
inline uint64_t track_of(uint64_t set, uint8_t index, Read read, void *user)
{
    uint64_t begin = 0, end = 0, track = 0;
    if (!get(read, user, set + SET_TRACKS_BEGIN, begin) || !get(read, user, set + SET_TRACKS_END, end) || end < begin)
        return 0;
    uint64_t count = (end - begin) / TRACK_STRIDE;
    if (count > MAX_TRACKS)
        return 0;
    if (index < count && get(read, user, begin + index * TRACK_STRIDE + TRACK_AT, track) && track)
        return track;
    for (uint64_t i = 0; i < count; i++)
        if (get(read, user, begin + i * TRACK_STRIDE + TRACK_AT, track) && track)
            return track;
    return 0;
}

inline bool overlaps(uint64_t set, uint64_t field, uint32_t mask, Read read, void *user)
{
    uint32_t own = 0;
    return get(read, user, set + field, own) && (own & mask) != 0;
}

inline uint32_t formats_of(uint64_t begin, uint64_t end, uint8_t index, uint64_t track, Read read, void *user)
{
    for (uint64_t set = begin; set != end; set += SET_STRIDE) {
        uint32_t formats = 0;
        if (track_of(set, index, read, user) == track && get(read, user, set + SET_FORMATS, formats))
            return formats;
    }
    return 0;
}

inline bool fill(uint64_t track, const std::array<uint32_t, DRY> &masks, Choice &c, Read read, void *user)
{
    Compounds found = c.compounds;
    for (std::size_t i = 0; i < DRY; i++) {
        uint8_t id = 0;
        if (!(c.dropped & (1u << i)))
            continue;
        if (!get(read, user, track + TRACK_COMPOUNDS + i * 8, found[i]) || !get(read, user, found[i], id) ||
            !(masks[i] & (1u << (id & 0x1f))))
            return false;
    }
    c.compounds = found;
    c.replaced = c.dropped;
    return true;
}

// `selection` is the session track's three compounds (TrackDataTrack +0x48), `system` the TrackDataSystem or 0.
// dropped is 0 when the game's own selection stands.
inline Choice choose(uint64_t cls, uint64_t selection, uint64_t system, Read read, void *user)
{
    Choice c;
    std::array<uint32_t, DRY> masks{};
    if (!cls || !selection || !read(cls + CLASS_OPTIONS, masks.data(), sizeof masks, user) ||
        !read(selection, c.compounds.data(), sizeof c.compounds, user))
        return {};
    for (std::size_t i = 0; i < DRY; i++) {
        uint8_t id = 0;
        bool holds = true;
        if (!several(masks[i]) || !c.compounds[i])
            continue;
        if (!get(read, user, c.compounds[i], id) || !class_holds(cls, id, read, user, holds))
            return {};
        if (!holds)
            c.dropped |= 1u << i;
    }
    if (!c.dropped)
        return c;
    for (std::size_t i = 0; i < DRY; i++)
        if (c.dropped & (1u << i))
            c.compounds[i] = 0;

    uint64_t track = selection - TRACK_COMPOUNDS, record = 0, begin = 0, end = 0;
    uint32_t modes = 0, seasons = 0;
    uint8_t index = 0;
    if (!system || !get(read, user, track + TRACK_RECORD, record) || !get(read, user, record + RECORD_INDEX, index) ||
        !get(read, user, cls + CLASS_MODES, modes) || !get(read, user, cls + CLASS_SEASONS, seasons) ||
        !get(read, user, system + SYSTEM_SETS_BEGIN, begin) || !get(read, user, system + SYSTEM_SETS_END, end) || end < begin ||
        (end - begin) % SET_STRIDE || (end - begin) / SET_STRIDE > MAX_SETS)
        return c;
    uint32_t formats = formats_of(begin, end, index, track, read, user);
    for (bool same_format : {true, false})
        for (uint64_t set = begin; set != end; set += SET_STRIDE) {
            if (!overlaps(set, SET_MODES, modes, read, user) || !overlaps(set, SET_SEASONS, seasons, read, user) ||
                (same_format && !overlaps(set, SET_FORMATS, formats, read, user)))
                continue;
            uint64_t own = track_of(set, index, read, user);
            if (own && fill(own, masks, c, read, user))
                return c;
        }
    return c;
}

}
