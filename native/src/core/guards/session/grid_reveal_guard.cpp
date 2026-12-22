#include "core/guards/mid_hook.hpp"
#include "core/guards/session/grid_reveal_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>

// Grid reveal team guard (re/db/functions.tsv Game_GridReveal_SetupFanCharacters).
//
// The season's grid reveal scene lines its teams up one at a time, loading each team's scene nodes by name from a table
// of 12 entries (F1_25.exe+0x5617e30) indexed by the team's position. The loop's bound is the career's team count and
// nothing compares it with the table, so a career with a 13th team (a My Team career with an add-on's extra grid team)
// reads the bytes after the table as a name pointer and faults in the node lookup: ACCESS_VIOLATION at
// F1_25.exe+0x23f96a on Steam build 26566308, called from the reveal setup at +0x3430d0.
//
// The game has layouts for 11 and 12 teams and uses the 10-team one for any other count. Past 12 teams that layout's
// places 11 and 12 show two of its first ten teams again, on the nodes grid_lineup_02 and grid_lineup_03, so at most 10
// different teams appear and the player's own may not be one of them.
//
// At the head of the loop's body (r13 = the team's position, rax = the team count) a career with more than 12 teams
// leaves the loop at its 11th place, by the exit its own bound check takes: the reveal shows what a 10-team career's
// would and the session carries on. A career with up to 12 teams runs the game's code unchanged.
//
// The site is found by byte scan; the exit is read from the loop's bound check before it.
// SWOFTY_GRID_REVEAL_GUARD=0 turns it off.

namespace {

namespace gr = runtime::grid_reveal;

const runtime::Sig S_TEAM{"site_Game_GridReveal_TeamLineup",
                          "49 FF C5 48 63 86 60 08 00 00 49 39 C5 0F 8D ?? ?? ?? ?? 4C 89 E9 48 C1 E1 06 83 F8 0C 74 21 83 "
                          "F8 0B 75 3C",
                          0x342e33,
                          runtime::Sig::addr,
                          0,
                          0x13,
                          0};

uintptr_t exit_at = 0;
gr::Tally tally;
safetyhook::MidHook h_team;

void team_lineup(safetyhook::Context &c)
{
    if (!gr::past_lineup(c.r13, c.rax))
        return;
    if (tally.first())
        swofty::log("[session] grid reveal: %llu teams, the scene has layouts for up to %llu; only %llu places are lined "
                    "up, so some teams, perhaps the player's, are not shown",
                    (unsigned long long)c.rax, (unsigned long long)gr::NAMED_TEAMS, (unsigned long long)gr::FALLBACK_TEAMS);
    c.rip = exit_at;
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_TEAM, "grid reveal team guard", "session");
    if (!at) {
        swofty::log("[session] grid reveal team guard off: needs %s, which this build does not resolve", S_TEAM.what);
        return 0;
    }
    int32_t rel = 0;
    std::memcpy(&rel, reinterpret_cast<const void *>(at - sizeof rel), sizeof rel);
    exit_at = gr::loop_exit(at, rel);
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] grid reveal team guard",
    .env = "SWOFTY_GRID_REVEAL_GUARD",
    .site = site,
    .destination = team_lineup,
    .hook = h_team,
    .armed = "a grid reveal with more than 12 teams lines up 10 of them instead of faulting",
};

}

SWOFTY_MID_HOOK_GUARD(grid_reveal, "grid reveal team guard", spec)
