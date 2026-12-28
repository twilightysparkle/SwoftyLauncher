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
// The player's own team can be missing too: a restored career whose team the save no longer holds. A race load then
// faults in the colour call of Game_GarageModelComponent_OnGaragesAssigned, the session livery's colours, the race
// crew's clothes and the grid's lead engineer. Each is left out for such a team, logged once per team.
//
// SWOFTY_ABSENT_TEAM_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace at = runtime::absent_team;
using at::CLOTHES_PATTERN;
using at::ENGINEER_ANCHOR;
using at::ENGINEER_PATTERN;
using at::GARAGE_PATTERN;
using at::LIVERY_PATTERN;
using at::LOOP_PATTERN;
using at::PANEL_PATTERN;
using at::PLAYER_ANCHOR;
using at::PLAYER_PATTERN;

const runtime::Sig S_LOOP{"site_Career_RnDGraph_TeamRowLoad", LOOP_PATTERN, 0x3542f7d, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_PLAYER{
    "site_Career_RnDGraph_PlayerColourRead", PLAYER_PATTERN, 0x3543083, runtime::Sig::addr, 0, PLAYER_ANCHOR, 0};
const runtime::Sig S_PANEL{"site_Team_RnDEntry_EnabledTest", PANEL_PATTERN, 0x1891563, runtime::Sig::addr, 0, 0, 0};

const runtime::Sig S_GARAGE{"site_Game_GarageModel_TeamColourCall", GARAGE_PATTERN, 0x2a9ebf2, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_LIVERY{"site_Sess_TeamColourModel_RecordColourRead", LIVERY_PATTERN, 0x2514d8b, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_CLOTHES{
    "site_Team_RaceCrewClothes_RecordColourRead", CLOTHES_PATTERN, 0x25a65e, runtime::Sig::addr, 0, 0, 0};
const runtime::Sig S_ENGINEER{
    "site_Game_GridLeadEngineer_SpawnCall", ENGINEER_PATTERN, 0x351a62, runtime::Sig::addr, 0, ENGINEER_ANCHOR, 0};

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
uintptr_t garage_at = 0, livery_at = 0, clothes_at = 0, engineer_at = 0;
std::set<uint32_t> bare;
safetyhook::MidHook h_garage, h_livery, h_clothes, h_engineer;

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

void say_bare(uint32_t team)
{
    std::lock_guard<std::mutex> hold(said_lock);
    if (!bare.insert(team).second)
        return;
    if (team == at::NONE)
        swofty::log("[career] session: a team of this career has no team record; its colours and crew are left as they are");
    else
        swofty::log("[career] session: team %u of this career has no team record (was the career restored without its "
                    "team?); its colours and crew are left as they are",
                    unsigned(team));
}

void garage_colours(safetyhook::Context &c)
{
    if (!at::skip_without(c.rdx, c, garage_at, at::GARAGE_SKIP))
        return;
    Game game;
    uint64_t place = 0, entrant = 0;
    uint32_t key = 0;
    bool named = game.u64(c.rsp + at::CALLER_ENTRANT, place) && game.u64(place, entrant) &&
                 game.read(entrant + at::ENTRANT_TEAM, &key, sizeof key);
    say_bare(named ? at::team_index(key) : at::NONE);
}

void livery_colours(safetyhook::Context &c)
{
    if (at::skip_without(c.rax, c, livery_at, at::LIVERY_SKIP))
        say_bare(at::team_index(uint32_t(c.r15)));
}

void crew_clothes(safetyhook::Context &c)
{
    if (at::skip_without(c.rax, c, clothes_at, at::CLOTHES_SKIP))
        say_bare(at::team_index(uint32_t(c.rdi)));
}

void lead_engineer(safetyhook::Context &c)
{
    if (!at::skip_without(c.rdx, c, engineer_at, at::ENGINEER_SKIP))
        return;
    Game game;
    uint32_t key = 0;
    say_bare(game.read(c.rsi + at::CUTSCENE_TEAM, &key, sizeof key) ? at::team_index(key) : at::NONE);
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
    garage_at = runtime::find(S_GARAGE, "absent team guard", "career");
    livery_at = runtime::find(S_LIVERY, "absent team guard", "career");
    clothes_at = runtime::find(S_CLOTHES, "absent team guard", "career");
    engineer_at = runtime::find(S_ENGINEER, "absent team guard", "career");
    int session = arm(h_garage, S_GARAGE, garage_at, garage_colours);
    session += arm(h_livery, S_LIVERY, livery_at, livery_colours);
    session += arm(h_clothes, S_CLOTHES, clothes_at, crew_clothes);
    session += arm(h_engineer, S_ENGINEER, engineer_at, lead_engineer);
    if (session == 4)
        swofty::log("[career] absent team guard armed: a session no longer faults on a career team with no team record");
}

}

SWOFTY_HOOK_GUARD(absent_team, "absent team guard", setup)
