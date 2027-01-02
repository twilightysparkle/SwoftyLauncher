#include "core/guards/career/season_names_logic.hpp"
#include "core/frontend/vm_string.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/lines.hpp"
#include "core/guards/on_demand.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/game.hpp>
#include <swofty/mem.hpp>

#include <safetyhook.hpp>

#include <cstddef>
#include <cstdint>
#include <mutex>
#include <set>
#include <string>

// Finished seasons' team names (season_names_logic.hpp).
//
// The Season Results screen (Team HQ > Standings) has a season picker, and Vm_TeamNubEntry_Populate names a row's team
// by today's name of the game team, so an addon that renames teams by year shows this year's names on old seasons.
// After the game has filled the row of an earlier season, its "team" text is replaced with the name the team in that
// career slot had in that season's year. Nothing else of the row changes, and nothing is written to the career.
//
// SWOFTY_SEASON_NAMES=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace sn = runtime::season_names;

constexpr const char *ENV = "SWOFTY_SEASON_NAMES";

const runtime::Sig S_NUB{
    "Vm_TeamNubEntry_Populate",
    "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 48 03 00 00 C5 F8 29 BC 24 30 03 00 00 C5 F8 29 B4 24 20 03 00 00 "
    "48 89 54 24 78 8B B4 24 C0",
    0x1827250,
    runtime::Sig::addr,
    0,
    0,
    0};
// Just before the team lookup of a row that isn't of the current season: edx holds the team key.
const runtime::Sig S_PAST_KEY{
    "season_names_past_team_key",
    "0F B7 44 24 6E 3D FF 3F 00 00 0F 84 ?? ?? ?? ?? 8B 54 24 6C 48 8D 8C 24 20 01 00 00 89 94 24 A8 00 00 00 E8",
    0x1827ac4,
    runtime::Sig::addr,
    0,
    0x14,
    0};

using Nub_t = uintptr_t(uintptr_t out, uintptr_t node, uintptr_t entrant, uintptr_t entity, uintptr_t extra,
                        uintptr_t shows_current, uintptr_t season, uintptr_t flag);

safetyhook::InlineHook h_nub;
safetyhook::MidHook h_key;
thread_local bool watching = false;
thread_local uint32_t team_key = 0;

uint32_t current_season(uintptr_t entity)
{
    swofty::game::CareerEntity e{};
    swofty::game::Championship c{};
    if (!entity || !mem::read(entity, e) || !e.current_championship ||
        !mem::read(reinterpret_cast<uintptr_t>(e.current_championship), c))
        return 0;
    return c.season_index;
}

void past_team_key(safetyhook::Context &c)
{
    if (watching)
        team_key = static_cast<uint32_t>(c.rdx);
}

void show_name(uintptr_t node, uint32_t season, uint32_t current)
{
    const runtime::PastTeamName past = runtime::career_past_team_name(season, current, team_key);
    const std::string &name = past.name;
    if (name.empty())
        return;
    frontend::vm::set_string(*swofty::game::g_Vm_Registry, reinterpret_cast<void *>(node), "team", name.c_str());
    static std::mutex lock;
    static std::set<std::string> said;
    std::lock_guard<std::mutex> hold(lock);
    if (said.insert(std::to_string(season) + " " + name).second)
        swofty::log("[career] season names: season %u's rows show %s (%d, year %s)", season + 1, name.c_str(), past.year,
                    past.worked_out ? "worked out" : "recorded");
}

uintptr_t nub_hook(uintptr_t out, uintptr_t node, uintptr_t entrant, uintptr_t entity, uintptr_t extra, uintptr_t shows_current,
                   uintptr_t season, uintptr_t flag)
{
    const uint32_t index = static_cast<uint32_t>(season);
    const uint32_t current = current_season(entity);
    watching = sn::past((shows_current & 0xff) != 0, (flag & 0xff) != 0, index, current);
    team_key = 0;
    const uintptr_t r = h_nub.call<uintptr_t>(out, node, entrant, entity, extra, shows_current, season, flag);
    if (watching && team_key)
        show_name(node, index, current);
    watching = false;
    return r;
}

class NamesGuard final : public guards::OnDemandGuard {
protected:
    bool install() override
    {
        char v[16];
        if (guards::env_off(ENV, v)) {
            swofty::log("%s", guards::lines::off("[career] season names", ENV, v).c_str());
            return false;
        }
        if (!swofty::game::g_Vm_Registry.address() || !swofty::game::Vm_Set_String.address() ||
            !swofty::game::Ne_Make_StrFromCStr.address()) {
            swofty::log("[career] season names off: this build does not resolve the view model's text");
            return false;
        }
        const uintptr_t nub = runtime::find(S_NUB, "career", "career");
        const uintptr_t key = runtime::find(S_PAST_KEY, "career", "career");
        if (!nub || !key) {
            swofty::log("[career] season names: not hooked: %s%s", nub ? "" : "team rows ", key ? "" : "team key");
            return false;
        }
        auto mid = safetyhook::MidHook::create(reinterpret_cast<void *>(key), &past_team_key);
        auto fn = safetyhook::InlineHook::create(reinterpret_cast<void *>(nub), reinterpret_cast<void *>(&nub_hook));
        if (!mid || !fn) {
            swofty::log("[career] season names: the hook failed");
            return false;
        }
        h_key = std::move(*mid);
        h_nub = std::move(*fn);
        swofty::log("[career] season names armed: an earlier season's results rows show its year's team names");
        return true;
    }
};

constinit NamesGuard names_guard;

}

namespace runtime {

void season_names_setup() { names_guard.arm(); }

}
