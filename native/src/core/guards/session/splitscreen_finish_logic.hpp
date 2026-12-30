#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>

// The split-screen finish gesture (splitscreen_finish_guard.cpp). When a local player finishes while the other still
// races, FeFlow_SessionStateSplitScreenMonitor_OnUpdate reads the in-car driver (+0x38) of that car's InCarDriver
// component and writes a gesture id to it with no null test. The single-player finish tests both.
//
// The component's spawn step (its this is component+0x18) makes no in-car driver when the car has no entrant, no driver
// or team entry, or no animation set for its team. Its three refusals are noted so the line at a catch can name the one.

namespace runtime::splitscreen_finish {

constexpr uintptr_t kDriver = 0x38;
constexpr uintptr_t kSpawnSelf = 0x18;
// Past `mov rax,[rax+0x38]` and `mov dword [rax+0x1ad8],0x14`.
constexpr uintptr_t kResume = 14;
constexpr size_t kTeam = 48;

inline bool driver_missing(const void *component)
{
    if (!component)
        return true;
    uintptr_t driver = 0;
    std::memcpy(&driver, static_cast<const uint8_t *>(component) + kDriver, sizeof driver);
    return !driver;
}

enum class Refusal : uint8_t { none, entrant, driver, animation };

struct Note {
    uintptr_t self = 0;
    Refusal why = Refusal::none;
    uint32_t car = 0;
    bool has_driver = false, has_team_entry = false;
    char team[kTeam] = {};
};

// The latest refusal of each of the last kSlots components that had one.
class Notes {
public:
    static constexpr size_t kSlots = 64;

    void add(const Note &n)
    {
        for (Note &s : slots_) {
            if (s.self == n.self) {
                s = n;
                return;
            }
        }
        slots_[next_++ % kSlots] = n;
    }

    Note of(uintptr_t component) const
    {
        for (const Note &s : slots_)
            if (component && s.self == component + kSpawnSelf)
                return s;
        return {};
    }

private:
    Note slots_[kSlots] = {};
    size_t next_ = 0;
};

inline void describe(const Note &n, char *out, size_t cap)
{
    switch (n.why) {
    case Refusal::entrant:
        std::snprintf(out, cap, "the game made it none: no entrant for car %u", n.car);
        return;
    case Refusal::driver:
        std::snprintf(out, cap, "the game made it none: car %u, driver %s, team entry %s", n.car,
                      n.has_driver ? "found" : "missing", n.has_team_entry ? "found" : "missing");
        return;
    case Refusal::animation:
        std::snprintf(out, cap, "the game made it none: no animation set for team \"%s\" (car %u)", n.team, n.car);
        return;
    case Refusal::none:
        break;
    }
    std::snprintf(out, cap, "no refusal of its entrant, driver or team animation set was seen");
}

}
