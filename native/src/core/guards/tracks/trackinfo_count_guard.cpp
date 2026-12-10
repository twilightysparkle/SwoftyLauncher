#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/tracks/trackinfo_count_logic.hpp"

#include <swofty/mixin.hpp>

#include <cstdint>

// Track info car count guard (re/bindings/game/site_Game_TrackInformationSystem_CarCountStore.json).
//
// Game_TrackInformationSystem_Update runs on the track information module (vtable 0x145c06960 on the KB build), which
// keeps three arrays sized for 32 cars: the car pointers at +0x50, their indices at +0x150 and four wheel indices each
// at +0x1d0, ending at +0x3d0. Once the TrackInformationSystem has loaded its height tiles, the update stores the
// vehicle table's count at +0x44 and fills one entry of each array per vehicle in the table, and
// Game_TrackInformationSystem_UpdateCarWheelSamples reads +0x44 entries from then on. With more than 32 cars in the
// table the fill writes past +0x3d0 into whatever follows the module.
//
// At site_Game_TrackInformationSystem_CarCountStore (the store of the count, which the fill loop then reads from eax)
// the guard lowers eax to 32: the first 32 cars of the vehicle table get their wheel samples and the cars after them
// none. The guard changes nothing while the table holds 32 cars or fewer.
//
// SWOFTY_TRACKINFO_COUNT_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace tc = runtime::trackinfo_count;

constexpr const char *MIXIN = "swofty_core.dll (track info car count guard)";
constexpr const char *SITE = "site_Game_TrackInformationSystem_CarCountStore";
constexpr int LOG_FIRST = 8;

guards::LogFirst<LOG_FIRST> lowered{"fills"};

void car_count(SwoftyContext *c)
{
    uint32_t count = uint32_t(c->rax);
    uint32_t kept = tc::fill_count(count);
    if (kept == count)
        return;
    c->rax = kept;
    if (auto line = lowered.note())
        swofty::log("[trackinfo] the track info wheel samples take the first %u of the vehicle table's %u cars; the other "
                    "%u get none%s",
                    kept, count, count - kept, line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::trackinfo_count,
                        {
                            .set = MIXIN,
                            .name = "[trackinfo] car count guard",
                            .env = "SWOFTY_TRACKINFO_COUNT_GUARD",
                            .needs = {SITE},
                            .mixins = {{SITE, SWOFTY_MIXIN_SITE, 100, (void *)&car_count, nullptr}},
                            .armed = "past 32 cars the track info wheel samples take the first 32 instead of writing "
                                     "past the module's arrays",
                        }};

}
