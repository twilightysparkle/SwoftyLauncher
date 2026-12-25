#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>

namespace runtime::cutscene_car {

constexpr int LOG_FIRST = 4;

constexpr uint64_t ACTOR_DRIVER = 0x198;
constexpr uint64_t ACTOR_VEHICLE = 0x1b2;
constexpr uint64_t ACTOR_TEAM = 0x31a;

// The references of the last scene driver whose car was not found: a kind in the low byte, a stat id in the high half.
struct Lost {
    bool known = false;
    uint32_t vehicle = 0;
    uint32_t driver = 0;
    uint32_t team = 0;
};

constexpr bool missing(uint64_t vehicle) { return vehicle == 0; }
constexpr unsigned kind(uint32_t ref) { return ref & 0xff; }
constexpr unsigned id(uint32_t ref) { return ref >> 16; }

// What a scene driver's spawn leaves for the part options: nothing when its car was found, so the note of one driver
// never names another's car.
template <class Read> Lost note(uint64_t vehicle, uint64_t actor, Read read)
{
    Lost lost;
    if (!missing(vehicle) || !actor)
        return lost;
    lost.known = read(actor + ACTOR_VEHICLE, lost.vehicle) && read(actor + ACTOR_DRIVER, lost.driver) &&
                 read(actor + ACTOR_TEAM, lost.team);
    return lost;
}

inline const char *describe(const Lost &lost, char *out, size_t size)
{
    if (lost.known)
        snprintf(out, size, "car %u (kind %u, handle %08x) of driver %u, team %u", id(lost.vehicle), kind(lost.vehicle),
                 lost.vehicle, id(lost.driver), id(lost.team));
    else
        snprintf(out, size, "a scene driver's car");
    return out;
}

}
