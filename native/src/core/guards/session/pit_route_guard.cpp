#include "core/guards/session/pit_route_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Pit stop route guard (the virtual performance set-up at F1_25.exe+0x38a3390 on Steam 26566308).
//
// Entering a session, the game measures the route of a pit stop: the track to the pit entry, the pit lane and the track
// after the pit exit. It takes each track part as end minus start, so on a track whose finish line lies inside one of
// them the length is a lap short and negative. The whole route then comes out negative and the game asks for about 2^64
// bytes for its table: a fatal heap error in GAME_DEFAULT, on every player's PC, at each session on that track.
//
// Where the game stores the last of these numbers, a part that crosses the finish line gets the lap back.
//
// SWOFTY_PIT_ROUTE_GUARD=0 turns it off.

namespace {

namespace pr = runtime::pit_route;
namespace guards = swofty_core::guards;

const runtime::Sig S_ROUTE{"virtual_performance_pit_route",
                           "C5 BA 5C D3 C4 C1 7A 11 95 E0 00 00 00 C5 FA 58 C1 C5 E2 5C C0 C4 C1 7A 11 85 E4 00 00 00",
                           0x38a5370,
                           runtime::Sig::addr,
                           0,
                           21,
                           0};

safetyhook::MidHook h_route;
guards::LogFirst<4> logged{"sessions"};

void route(safetyhook::Context &c)
{
    pr::Route before;
    if (!pr::fix(c.r13, c.xmm0.f32[0], before))
        return;
    if (auto line = logged.note())
        swofty::log(
            "[session] pit stop route: the finish line lies inside it, so %.0f m to the pit entry and %.0f m from the pit "
            "exit became %.0f m and %.0f m%s",
            before.to_entry, before.from_exit, pr::load<float>(c.r13 + pr::TO_ENTRY_LENGTH),
            pr::load<float>(c.r13 + pr::FROM_EXIT_LENGTH), line.tail);
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_ROUTE, "pit stop route guard", "session");
    if (!at)
        swofty::log("[session] pit stop route guard off: needs %s, which this build does not resolve", S_ROUTE.what);
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] pit stop route guard",
    .env = "SWOFTY_PIT_ROUTE_GUARD",
    .site = site,
    .destination = route,
    .hook = h_route,
    .armed = "a track whose finish line lies next to the pit entry or exit loads instead of running out of memory",
};

}

SWOFTY_MID_HOOK_GUARD(pit_route, "pit stop route guard", spec)
