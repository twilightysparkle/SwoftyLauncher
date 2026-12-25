#pragma once

#include <cstdint>
#include <cstring>

namespace runtime::pit_route {

inline constexpr uint64_t LAP_LENGTH = 0xbc;
inline constexpr uint64_t TO_ENTRY_LENGTH = 0xc8;
inline constexpr uint64_t PIT_LANE_LENGTH = 0xd4;
inline constexpr uint64_t PIT_LANE_OFFSET = 0xd8;
inline constexpr uint64_t FROM_EXIT_LENGTH = 0xe0;
inline constexpr uint64_t TRACK_SPLINE = 0xf8;
inline constexpr uint64_t SPLINE_CLOSED = 0x88;

// The pit stop route in metres: along the track to the pit entry, the pit lane, along the track from the pit exit. The
// offsets turn a distance along the route into one along the pit lane and along the track after it.
struct Route {
    float to_entry = 0, pit_lane = 0, from_exit = 0;
    float pit_lane_offset = 0, from_exit_offset = 0;
};

// The game takes each track part as end minus start. A part that crosses the finish line comes out a lap short, so it
// gets the lap back; the game's own reads of the track wrap at the lap. Returns false when nothing is changed.
inline bool wrap(Route &r, float lap, bool closed)
{
    if (!closed || !(lap > 0))
        return false;
    const bool entry = r.to_entry < 0 && r.to_entry + lap > 0;
    const bool exit = r.from_exit < 0 && r.from_exit + lap > 0;
    if (entry) {
        r.to_entry += lap;
        r.pit_lane_offset = -r.to_entry;
        r.from_exit_offset -= lap;
    }
    if (exit)
        r.from_exit += lap;
    return entry || exit;
}

template <typename T> T load(uint64_t at)
{
    T v;
    std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
    return v;
}

inline void store(uint64_t at, float v) { std::memcpy(reinterpret_cast<void *>(at), &v, sizeof v); }

inline bool fix(uint64_t performance, float &from_exit_offset, Route &before)
{
    const uint64_t spline = load<uint64_t>(performance + TRACK_SPLINE);
    if (!spline)
        return false;
    Route r{load<float>(performance + TO_ENTRY_LENGTH), load<float>(performance + PIT_LANE_LENGTH),
            load<float>(performance + FROM_EXIT_LENGTH), load<float>(performance + PIT_LANE_OFFSET), from_exit_offset};
    before = r;
    if (!wrap(r, load<float>(performance + LAP_LENGTH), load<uint8_t>(spline + SPLINE_CLOSED) != 0))
        return false;
    store(performance + TO_ENTRY_LENGTH, r.to_entry);
    store(performance + PIT_LANE_OFFSET, r.pit_lane_offset);
    store(performance + FROM_EXIT_LENGTH, r.from_exit);
    from_exit_offset = r.from_exit_offset;
    return true;
}

}
