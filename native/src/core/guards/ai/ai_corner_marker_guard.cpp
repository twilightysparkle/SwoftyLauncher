#include "core/guards/ai/ai_corner_logic.hpp"
#include "core/guards/ai/ai_corner_marker_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <cstdint>

// AI corner marker guard (re/bindings/ai/Ai_TrackLine_FindSideMarkerInCorner.json, F1_25.exe+0x66eec0 on the KB build).
//
// The last pass of the track-line query (Ai_Overtake_EvaluateGap) looks for the first side marker inside the corner,
// starting from the marker on the gate of the corner start line behind the car:
// [[[result+0x20]+0x18]+0xc8]+0x18, with no null check. A track whose AI line has an incomplete set of corner lines,
// such as a converted track, can leave that gate without its marker: ACCESS_VIOLATION reading 0x18 at +0x4e
// (F1_25.exe+0x66f95e on EA 1.0.145). The other passes of the query do not take the gate's marker.
//
// The guard wraps the function. When the corner start line, its gate or the gate's marker is missing it writes what
// the function writes when it finds no marker (result+0x28 = 0, result+0x34 = 1e38), so the query's +0x49 flag stays
// clear. Otherwise the game's function runs unchanged. The first skip is logged.
//
// SWOFTY_AI_CORNER_MARKER_GUARD=0 turns it off.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (ai corner marker guard)";
constexpr const char *FIND = "Ai_TrackLine_FindSideMarkerInCorner";

namespace guards = swofty_core::guards;
namespace acm = runtime::ai_corner_marker;

using Find = void(void *, float, void *, int32_t);
Find *orig_find = nullptr;
runtime::ai_corner::Tally tally;

void find(void *result, float car_distance, void *spline, int32_t car)
{
    acm::Gap gap = acm::gap(reinterpret_cast<uint64_t>(result));
    if (gap == acm::Gap::none) {
        orig_find(result, car_distance, spline, car);
        return;
    }
    acm::no_side_marker(reinterpret_cast<uint64_t>(result));
    if (tally.first())
        swofty::log("[ai] corner marker: car %d has %s on this track's AI line (incomplete corner lines); it gets no "
                    "side marker inside that corner",
                    int(car), acm::describe(gap));
}

guards::SiteGuard guard{guards::CoreSetId::ai_corner_marker_guard,
                        {
                            .set = MIXIN,
                            .name = "[ai] corner marker guard",
                            .env = "SWOFTY_AI_CORNER_MARKER_GUARD",
                            .needs = {FIND},
                            .mixins = {{FIND, SWOFTY_MIXIN_WRAP, 100, (void *)&find, (void **)&orig_find}},
                            .armed = "a car whose corner start line or its marker is missing gets no side marker "
                                     "inside that corner",
                        }};

}
