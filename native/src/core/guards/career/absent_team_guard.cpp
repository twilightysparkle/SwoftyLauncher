#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/pages.hpp"
#include "core/runtime/runtime.hpp"
#include "core/guards/career/absent_team_logic.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>
#include <mutex>
#include <set>

// Absent team guard (re/db/functions.tsv Team_Build_RnDTeamEntry, Team_Insert_RecordByStatId).
//
// A career saves the teams it was made with. When the add-on that seated one of them is off, no entrant list names
// that team, Sess_Load_Teams loads no record for it, and Team HQ's R&D screens read the record with no null test: the
// performance comparison panel (Team_Build_RnDTeamEntry) reads its name (F1_25.exe+0x1893335 on Steam 26566308) and
// the R&D graph reads its menu colour at +0x57c (+0x354551a). The panel leaves such a team out; the graph draws its
// line grey from a blank record of the core's own. No team record is created and nothing the game saves changes, so
// turning the add-on back on brings the team back.
//
// SWOFTY_ABSENT_TEAM_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace at = runtime::absent_team;
using at::LOOP_PATTERN;
using at::PANEL_PATTERN;
using at::PLAYER_ANCHOR;
using at::PLAYER_PATTERN;

const runtime::Sig S_LOOP{"site_Career_RnDGraph_TeamRowLoad", LOOP_PATTERN, 0x3542f7d, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_PLAYER{
    "site_Career_RnDGraph_PlayerColourRead", PLAYER_PATTERN, 0x3543083, runtime::Sig::addr, 0, PLAYER_ANCHOR, 0};
const runtime::Sig S_PANEL{"site_Team_RnDEntry_EnabledTest", PANEL_PATTERN, 0x1891563, runtime::Sig::addr, 0, 0, 0};

struct Game {
    bool u64(uint64_t a, uint64_t &out) { return mem::read(static_cast<uintptr_t>(a), out); }

    bool read(uint64_t a, void *out, size_t n)
    {
        if (!mem::readable(static_cast<uintptr_t>(a), n))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(a), n);
        return true;
    }

    bool write(uint64_t a, const void *from, size_t n)
    {
        if (!runtime::pages::read_write_span(static_cast<uintptr_t>(a), n))
            return false;
        std::memcpy(reinterpret_cast<void *>(a), from, n);
        return true;
    }
};

uintptr_t loop_at = 0;
bool graph_said = false;
std::set<uint32_t> named, targeted;
std::mutex said_lock;
safetyhook::MidHook h_loop, h_player, h_panel;

const uint8_t *blank()
{
    static uint8_t record[at::BLANK_SIZE];
    static const bool made = (std::memcpy(record + at::COLOUR, &at::GREY, sizeof at::GREY), true);
    (void)made;
    return record;
}

void say_graph()
{
    std::lock_guard<std::mutex> hold(said_lock);
    if (graph_said)
        return;
    graph_said = true;
    swofty::log("[career] R&D graph: a team of this career has no team record (is the add-on that brought it in off?); "
                "its line is drawn grey");
}

void loop_row(safetyhook::Context &c)
{
    Game game;
    if (at::loop_site(game, c, loop_at, blank()))
        say_graph();
}

void player_row(safetyhook::Context &c)
{
    if (at::player_site(c, blank()))
        say_graph();
}

void panel(safetyhook::Context &c)
{
    Game game;
    uint32_t gone[at::MAX_ENTRIES] = {};
    uint32_t target = at::NONE;
    size_t left = at::panel_site(game, c, gone, target);
    std::lock_guard<std::mutex> hold(said_lock);
    for (size_t i = 0; i < left; ++i)
        if (named.insert(gone[i]).second)
            swofty::log("[career] R&D comparison: team stat id %u of this career has no team record (is the add-on "
                        "that brought it in off?); left out",
                        unsigned(gone[i] >> 16));
    if (target != at::NONE && targeted.insert(target).second)
        swofty::log("[career] R&D comparison: team stat id %u is the one compared against; the panel uses another team, or "
                    "shows none",
                    unsigned(target >> 16));
}

bool arm(safetyhook::MidHook &slot, const runtime::Sig &s, uintptr_t address, safetyhook::MidHookFn fn)
{
    if (!address) {
        swofty::log("[career] absent team guard: %s is not resolved on this build, so its screen can still fault", s.what);
        return false;
    }
    runtime::loader::Installed r = runtime::loader::install(slot, address, s.what, fn);
    if (!r)
        swofty::log("[career] absent team guard: %s: the hook failed: %s", s.what, r.error.c_str());
    return bool(r);
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_ABSENT_TEAM_GUARD", v)) {
        swofty::log("[career] absent team guard off (SWOFTY_ABSENT_TEAM_GUARD=%s)", v);
        return;
    }
    loop_at = runtime::find(S_LOOP, "absent team guard", "career");
    uintptr_t player_at = runtime::find(S_PLAYER, "absent team guard", "career");
    uintptr_t panel_at = runtime::find(S_PANEL, "absent team guard", "career");
    blank();
    int armed = arm(h_loop, S_LOOP, loop_at, loop_row);
    armed += arm(h_player, S_PLAYER, player_at, player_row);
    armed += arm(h_panel, S_PANEL, panel_at, panel);
    if (armed == 3)
        swofty::log("[career] absent team guard armed: R&D screens no longer fault on a career team whose add-on is off");
}

}

SWOFTY_HOOK_GUARD(absent_team, "absent team guard", setup)
