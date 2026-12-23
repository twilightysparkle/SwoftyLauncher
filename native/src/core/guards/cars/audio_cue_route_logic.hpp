#pragma once

#include <cstdint>
#include <cstring>

namespace runtime::audio_cue_route {

inline constexpr uint64_t CAR_ROUTES_BEGIN = 0x108;
inline constexpr uint64_t CAR_ROUTES_END = 0x110;
inline constexpr uint64_t ROUTE_SIZE = 0xa70;
inline constexpr int64_t TRACK_ROUTE = 0;

struct Choice {
    int64_t route;
    uint64_t routes;
    bool replaced;
};

inline uint64_t word(uint64_t at)
{
    uint64_t v;
    std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
    return v;
}

// The route the cue reads its lanes from: the car's own, or the track when the car's own is not in its route table. A
// table with no route in it is left to the game.
inline Choice choose(uint64_t car, int64_t route)
{
    const uint64_t begin = word(car + CAR_ROUTES_BEGIN), end = word(car + CAR_ROUTES_END);
    const uint64_t routes = begin && end > begin ? (end - begin) / ROUTE_SIZE : 0;
    if (!routes || (route >= 0 && uint64_t(route) < routes))
        return {route, routes, false};
    return {TRACK_ROUTE, routes, true};
}

}
