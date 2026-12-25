#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/tracks/track_space_gap_logic.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Track space gap guard (re/bindings/game/Game_TrackSpace_LapDistance.json).
//
// Game_TrackSpace_LapDistance(system, volume, position) returns the lap distance of a position inside a volume of the
// track's TrackSpace. Its callers take the volume from Game_TrackSpace_FindVolume, which returns 0 for a position that
// no volume holds, as an added track with a gap in its track space has. Game_LapSectors_InitFromTrack passes that 0 on
// for the start position, and the function's first read of the volume faults: ACCESS_VIOLATION reading 0x0 at
// F1_25.exe+0x45f638c on Steam 26566308 (two tracks, as the car leaves the garage or the game resumes from pause).
//
// With no volume the guard measures in the one Game_TrackSpace_NearestVolume finds on the same grid (system+0x8), which
// is how the game itself places a position off the track. The function clamps the position to the volume's piece of the
// centre line, so the result is a distance on the lap. A track space with no volumes at all gives 0, the function's own
// answer for a system without a grid. A call with a volume runs the game's code unchanged.
//
// SWOFTY_TRACK_SPACE_GAP_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace gap = runtime::track_space_gap;

constexpr const char *MIXIN = "swofty_core.dll (track space gap guard)";
constexpr const char *TARGET = "Game_TrackSpace_LapDistance";
constexpr const char *NEAREST = "Game_TrackSpace_NearestVolume";

using LapDistance = float(void *, void *, const float *);
using NearestVolume = void *(void *, const float *);
LapDistance *orig_lap_distance = nullptr;
uintptr_t nearest_volume = 0;
guards::LogFirst<gap::LOG_FIRST> gaps{"positions"};

uint64_t nearest(uint64_t grid, uint64_t position)
{
    auto find = reinterpret_cast<NearestVolume *>(nearest_volume);
    return uint64_t(find(reinterpret_cast<void *>(grid), reinterpret_cast<const float *>(position)));
}

float lap_distance(void *system, void *volume, const float *position)
{
    if (volume)
        return orig_lap_distance(system, volume, position);
    uint64_t grid = 0;
    if (!system || !swofty::mem::read(uintptr_t(system) + gap::GRID, grid))
        grid = 0;
    uint64_t use = gap::volume_for(0, grid, uint64_t(position), nearest);
    if (auto line = gaps.note())
        swofty::log("[trackspace] a position is outside the track's track space, so %s%s",
                    use ? "its lap distance is measured from the nearest part of the track" : "its lap distance is 0", line.tail);
    return use ? orig_lap_distance(system, reinterpret_cast<void *>(use), position) : 0.0f;
}

guards::SiteGuard guard{guards::CoreSetId::track_space_gap,
                        {
                            .set = MIXIN,
                            .name = "[trackspace] gap guard",
                            .env = "SWOFTY_TRACK_SPACE_GAP_GUARD",
                            .keeps = {{NEAREST, &nearest_volume}},
                            .needs = {TARGET, NEAREST},
                            .mixins = {{TARGET, SWOFTY_MIXIN_WRAP, 100, (void *)&lap_distance, (void **)&orig_lap_distance}},
                            .armed = "a position outside the track's track space takes the lap distance of the nearest "
                                     "part of the track instead of faulting",
                        }};

}
