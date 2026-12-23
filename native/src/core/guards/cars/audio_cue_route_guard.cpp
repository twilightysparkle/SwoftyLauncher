#include "core/guards/cars/audio_cue_route_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Audio cue route guard (Snd_GameAudioManager_Update, F1_25.exe+0xa04dc0 on Steam 26566308).
//
// The track limits audio cue takes the track's edges from the player's car: its AI route (+0x178) indexes a table of
// 0xa70-byte routes (+0x108 to +0x110), the track and the pit lane. The AI update writes route 3, no route, and sets
// +0x185 on a car it finds on none of them, such as one beside the track. The same function's loop over the other cars
// skips a car with +0x185 set and the pit lane code checks for both; the cue checks for neither, so it reads past the table
// and hands what is there to Game_TrackSpline_EvalFrameAtNode as a lane: a fault at F1_25.exe+0x67a177.
//
// Where the cue indexes the table, a route outside it becomes the track's, whose lanes are there whether the car is on
// it or not, so the cue goes on from the nearest point of the track. A route in the table is not changed, nor is any
// game data.
//
// SWOFTY_AUDIO_CUE_ROUTE_GUARD=0 turns it off.

namespace {

namespace acr = runtime::audio_cue_route;
namespace guards = swofty_core::guards;

const runtime::Sig S_ROUTE{"track_limit_cue_route",
                           "4C 63 81 78 01 00 00 48 8B B9 08 01 00 00 49 69 E8 70 0A 00 00 48 8B 4C 2F 40",
                           0xa066b7,
                           runtime::Sig::addr,
                           0,
                           14,
                           0};

safetyhook::MidHook h_route;
guards::LogFirst<4> logged{"cues"};

void route(safetyhook::Context &c)
{
    const acr::Choice choice = acr::choose(c.rcx, int64_t(c.r8));
    if (!choice.replaced)
        return;
    if (auto line = logged.note())
        swofty::log("[audio] track limits cue: the player's car is on none of the %llu AI routes (route %lld); the cue follows "
                    "the track's%s",
                    static_cast<unsigned long long>(choice.routes), static_cast<long long>(c.r8), line.tail);
    c.r8 = uintptr_t(choice.route);
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_ROUTE, "track limits cue guard", "audio");
    if (!at)
        swofty::log("[audio] track limits cue guard off: needs %s, which this build does not resolve", S_ROUTE.what);
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[audio] track limits cue guard",
    .env = "SWOFTY_AUDIO_CUE_ROUTE_GUARD",
    .site = site,
    .destination = route,
    .hook = h_route,
    .armed = "a car on none of the track's AI routes gets the cue from the track's own instead of faulting",
};

}

SWOFTY_MID_HOOK_GUARD(audio_cue_route, "track limits cue guard", spec)
