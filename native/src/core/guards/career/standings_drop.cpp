#include "core/career/career_state.hpp"
#include "core/guards/career/standings_drop_logic.hpp"
#include "core/guards/career/standings_recount_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/lines.hpp"
#include "core/guards/memory.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/game/career.hpp>
#include <swofty/game/core.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <map>
#include <mutex>
#include <string>
#include <vector>

// Dropped scores (re/db/functions.tsv Career_Recompute_SeasonStandings, Career_Compare_StandingsEntries).
//
// The drivers' standings of a season (F1SeasonStandings, embedded in Season at +0x2a8) hold the points each session
// scored (+0x20: rounds of 0x20 bytes {allocator, sessions begin, end, capacity}, sessions of 0x28 bytes {allocator,
// records begin, end, capacity, session id at +0x20}, records {u32 key, i32 points}) and the cumulative table
// (+0x40, the same shape): the session's table is a copy of the previous one plus the session's points, entries
// {u32 key, i32 total}. Career_Recompute_SeasonStandings (0x140b2fa60, a jmp to the .data1 body 0x149618ee0) refreshes
// the points, adds every new session to the table and sorts every table session with Career_Compare_StandingsEntries
// (total, then the countback of finishing positions, then the key). The constructors' standings sum the drivers'
// points, not this table, so they keep counting every result.
//
// After the game's recompute, a data group with a rule has every table entry set to the sum of the best N
// per-round totals of the driver up to that session, taken from the points records, which stay gross, and each
// table session is sorted again with the game's own predicate. The totals are absolute, so a later recompute that
// adds a session on top of a counted table is corrected the same way.
//
// The rule is set by set_dropped_scores(data group, N) and applies while the loaded career is filed under that data
// group, to the seasons of the current championship. The hook is installed by the first set_dropped_scores call with a best above 0, so a launch with no
// such addon never runs through it. SWOFTY_STANDINGS_DROP=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace sd = runtime::standings_drop;

// The recompute is a protector thunk whose filler differs per build: it is found from a season loop's call
// (0x140ae95a2, rcx = season + 0x2a8).
const runtime::Sig S_RECOMPUTE{"Career_Recompute_SeasonStandings",
                               "E8 ?? ?? ?? ?? 48 89 F9 31 D2 E8 ?? ?? ?? ?? 49 8B 8F 10 05 00 00",
                               0xb2fa60,
                               runtime::Sig::rel32,
                               0,
                               1,
                               5};
const runtime::Sig S_COMPARE{
    "Career_Compare_StandingsEntries", "41 56 56 57 53 48 81 EC 08 01 00 00 41 8B 40 04", 0xb317a0, runtime::Sig::addr, 0, 0, 0};

// The layout above was checked on both 1.0.145 builds (EA 1.0.145: re/research/ea-1-0-145.md). Read by the same
// instruction in a body that is the same on each build (re/tools/sigport.py --witness at the KB RVA): Season +0x2a8 and
// the entry's season at +8 (the season loop 0xae9550), the championship +0x1058 and its seasons +0x548, +0x550
// (0x7b2140), entries {key, total} (the compare 0xb317a0). Used by the same instructions in the protector's relocated
// bodies (each use compared): the rounds +0x20 and +0x40, 0x20-byte rounds and 0x28-byte sessions (the recompute
// 0x9618ee0), the session id +0x20 and the 8-byte records (its callees 0x962eee0 and 0x962fff0).
namespace bp = runtime::build_proof;
constexpr bp::Proof STANDINGS_LAYOUT{"the season standings' layout (+0x2a8, +0x20, +0x40, sessions 0x28 with the id at "
                                     "+0x20; the championship +0x1058, +0x548)",
                                     bp::bit(bp::Build::kb) | bp::bit(bp::Build::steam_1_0_145) | bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate DROPPED_SCORES{"dropped scores", &STANDINGS_LAYOUT};

using Compare_t = bool(void *ctx, const void *a, const void *b);
using Recompute_t = void(void *standings, char mode);

std::mutex rules_lock;
std::map<std::string, uint32_t> rules;
safetyhook::InlineHook h_recompute;
Compare_t *compare = nullptr;
bool logged_apply = false;

bool is_current_season(uintptr_t standings)
{
    const SwoftyCareer *c = runtime::career_table();
    auto e = c && c->entity ? reinterpret_cast<uintptr_t>(c->entity()) : 0;
    return e && mem::object_like(e) && sd::in_championship(e, standings, guards::read_if_readable, nullptr);
}

uint32_t rule_for_loaded_career()
{
    {
        std::lock_guard<std::mutex> hold(rules_lock);
        if (rules.empty())
            return 0;
    }
    const SwoftyCareerContent *t = runtime::career_content_table();
    char group[128] = {};
    if (!t || !t->data_group || t->data_group(nullptr, group, sizeof group) != SWOFTY_ASSET_OK)
        return 0;
    std::lock_guard<std::mutex> hold(rules_lock);
    auto it = rules.find(group);
    return it == rules.end() ? 0 : it->second;
}

sd::TableEntry *game_entries(uint64_t at, size_t count, void *)
{
    return mem::readable(uintptr_t(at), count * sizeof(sd::TableEntry)) ? reinterpret_cast<sd::TableEntry *>(at) : nullptr;
}

bool game_less(const sd::TableEntry &a, const sd::TableEntry &b, void *ctx) { return compare(ctx, &a, &b); }

void recount(uintptr_t standings, uint32_t best)
{
    std::vector<sd::PointsRound> points;
    if (!sd::read_points(standings, guards::read_if_readable, nullptr, points) || points.empty())
        return;
    uint64_t packed = 0;
    bool have_packed = sd::table_key(standings, guards::read_if_readable, nullptr, packed);
    struct Ctx {
        uintptr_t standings;
        uint64_t *packed;
    } ctx{standings, &packed};
    sd::Recounted done = sd::recount_table(standings, points, best, guards::read_if_readable, nullptr, game_entries,
                                           compare && have_packed ? game_less : nullptr, &ctx);
    if (!logged_apply || done.changed) {
        swofty::log("[career] dropped scores: best %u results count; %zu table session(s) recounted, %zu total(s) changed", best,
                    done.sessions, done.changed);
        logged_apply = true;
    }
}

void recompute_hook(void *standings, char mode)
{
    h_recompute.call<void>(standings, mode);
    uint32_t best = rule_for_loaded_career();
    if (!best || !standings || !is_current_season(reinterpret_cast<uintptr_t>(standings)))
        return;
    recount(reinterpret_cast<uintptr_t>(standings), best);
}

const runtime::Sig S_REBUILD_CHAMPIONSHIP{
    "Career_Rebuild_ChampionshipStandings",
    "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 48 01 00 00 C5 F8 29 BC 24 30 01 00 00 C5 F8 29 B4 24 "
    "20 01 00 00 4C 89 C6 48 89 D7 4C 8B A9 40 03 00 00",
    0xae78f0,
    runtime::Sig::addr,
    0,
    0,
    0};
const runtime::Sig S_REBUILD_SEASON{
    "Career_Rebuild_SeasonStandings",
    "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 08 01 00 00 C5 F8 29 BC 24 F0 00 00 00 C5 F8 29 B4 24 E0 "
    "00 00 00 4C 89 CE",
    0xae8040,
    runtime::Sig::addr,
    0,
    0,
    0};

using RebuildChampionship_t = void(void *champ_list, void *extra_points, void *extra_e);
using RebuildSeason_t = void(void *season, void *order_a, void *order_b, void *extra_points, void *extra_e);

safetyhook::InlineHook h_rebuild_championship, h_rebuild_season;

// Standings the game built before the season's points were in (standings_recount_logic.hpp). At Continue the game builds
// them before a Progressive career's year is known: the add-on reports it once the career has loaded. The rebuild runs in
// Team HQ's first frame, before a player can end the season there, and enters the function where the game does, so every
// hook on it runs. SWOFTY_STANDINGS_RECOUNT=0 turns it off.
namespace sr = runtime::standings_recount;

constexpr bp::Gate RECOUNT{"standings recount", &STANDINGS_LAYOUT};
constexpr bp::Gate SEASON_POINTS{"finished season points", &STANDINGS_LAYOUT};
constexpr size_t MOST_SEASONS = 128;
constexpr uint64_t RECOUNT_EVERY_MS = 250;

std::mutex recount_lock;
sr::Recount late;
RebuildChampionship_t *recount_rebuild = nullptr;
uint64_t recount_next_ms = 0;
std::atomic<bool> recount_owed{false};

bool holds_points(const void *list)
{
    swofty::game::NeOptionalVec v{};
    return list && mem::read(list, v) && v.engaged && v.begin != v.end;
}

// Whether the loaded career sits in Team HQ and may have its rebuild; `since` gets when Team HQ's update began.
bool in_team_hq(const SwoftyCareer *c, uint64_t now, uint64_t &since)
{
    SwoftyCareerState s{};
    if (c->state(&s) != SWOFTY_ASSET_OK || !s.loaded || s.humans > 1 ||
        (s.mode != SWOFTY_CAREER_DRIVER && s.mode != SWOFTY_CAREER_MY_TEAM) || runtime::online_career_in_room())
        return false;
    const bool due = now >= recount_next_ms;
    if (due)
        recount_next_ms = now + RECOUNT_EVERY_MS;
    auto status = [&](const char *name, uint64_t &age) {
        uint32_t s = 0;
        c->flow_status(career::state::djb2(name), &s, &age);
        return s;
    };
    uint64_t age = 0;
    if (status("StateTeamHQUpdate", age) != sr::UPDATING)
        return false;
    {
        std::lock_guard<std::mutex> hold(recount_lock);
        since = late.first_update(now - age);
    }
    return sr::team_hq_ready(status, due);
}

sr::List career_list(const SwoftyCareer *c)
{
    sr::List l;
    swofty::game::CareerEntity e{};
    auto at = reinterpret_cast<uintptr_t>(c->entity());
    if (!at || !mem::read(at, e) || e.entrant_update_busy || !e.current_championship)
        return l;
    const uintptr_t list =
        reinterpret_cast<uintptr_t>(e.current_championship) + offsetof(swofty::game::Championship, list_vtable);
    if (mem::read(list, l.vtable))
        l.at = list;
    return l;
}

// The current season's scores of the championship whose list is at `list`; false when they don't read whole.
bool season_scores(uint64_t list, std::vector<sd::PointsRound> &out)
{
    swofty::game::Championship c{};
    swofty::game::ChampionshipSeasonEntry entry{};
    if (!mem::read(uintptr_t(list) - offsetof(swofty::game::Championship, list_vtable), c) || !c.seasons_begin ||
        c.seasons_end <= c.seasons_begin || c.season_index >= size_t(c.seasons_end - c.seasons_begin) ||
        !mem::read(reinterpret_cast<uintptr_t>(c.seasons_begin + c.season_index), entry) || !entry.season)
        return false;
    return sr::read_scores(reinterpret_cast<uintptr_t>(entry.season) + sd::SEASON_STANDINGS, guards::read_if_readable, nullptr,
                           out);
}

void rebuild_championship_hook(void *champ_list, void *extra_points, void *extra_e)
{
    sr::List list{reinterpret_cast<uintptr_t>(champ_list), 0, holds_points(extra_points) || holds_points(extra_e)};
    const sr::Rules with = runtime::era_career_standings_rebuild("championship standings rebuild");
    h_rebuild_championship.call<void>(champ_list, extra_points, extra_e);
    if (!mem::read(list.at, list.vtable))
        return;
    std::lock_guard<std::mutex> hold(recount_lock);
    late.rebuilt(list, with);
    recount_owed = recount_rebuild && late.owed();
}

struct SeasonRebuild {
    void *season, *order_a, *order_b, *extra_points, *extra_e;
};

void run_rebuild_season(void *arg)
{
    const auto *r = static_cast<const SeasonRebuild *>(arg);
    h_rebuild_season.call<void>(r->season, r->order_a, r->order_b, r->extra_points, r->extra_e);
}

// Where `season` stands in the loaded career's current championship, and which season is its current one.
bool championship_season(const void *season, size_t &index, size_t &current)
{
    static const bool layout = runtime::holds(SEASON_POINTS);
    const SwoftyCareer *c = layout ? runtime::career_table() : nullptr;
    const auto at = c && c->entity ? reinterpret_cast<uintptr_t>(c->entity()) : 0;
    swofty::game::CareerEntity e{};
    swofty::game::Championship championship{};
    if (!season || !at || !mem::read(at, e) || !e.current_championship ||
        !mem::read(reinterpret_cast<uintptr_t>(e.current_championship), championship) || !championship.seasons_begin ||
        championship.seasons_end <= championship.seasons_begin)
        return false;
    const size_t count = static_cast<size_t>(championship.seasons_end - championship.seasons_begin);
    current = championship.season_index;
    for (index = 0; index < count && index < MOST_SEASONS; index++) {
        swofty::game::ChampionshipSeasonEntry entry{};
        if (!mem::read(reinterpret_cast<uintptr_t>(championship.seasons_begin + index), entry))
            return false;
        if (entry.season == season)
            return current < count;
    }
    return false;
}

void rebuild_season_hook(void *season, void *order_a, void *order_b, void *extra_points, void *extra_e)
{
    runtime::era_career_standings_rebuild("season standings rebuild");
    SeasonRebuild r{season, order_a, order_b, extra_points, extra_e};
    size_t index = 0, current = 0;
    if (championship_season(season, index, current))
        runtime::era_career_season_points(index, current, run_rebuild_season, &r);
    else
        run_rebuild_season(&r);
}

class RulesGuard final : public guards::OnDemandGuard {
protected:
    bool install() override
    {
        char v[16];
        if (guards::env_off("SWOFTY_STANDINGS_RULES", v)) {
            swofty::log("%s", guards::lines::off("[career] standings rules", "SWOFTY_STANDINGS_RULES", v).c_str());
            return false;
        }
        uintptr_t championship = runtime::find(S_REBUILD_CHAMPIONSHIP, "career", "career");
        uintptr_t season = runtime::find(S_REBUILD_SEASON, "career", "career");
        if (!championship || !season) {
            swofty::log("[career] standings rules: not hooked: %s%s", championship ? "" : "championship rebuild ",
                        season ? "" : "season rebuild");
            return false;
        }
        auto a = safetyhook::InlineHook::create(reinterpret_cast<void *>(championship),
                                                reinterpret_cast<void *>(&rebuild_championship_hook));
        auto b = safetyhook::InlineHook::create(reinterpret_cast<void *>(season), reinterpret_cast<void *>(&rebuild_season_hook));
        if (!a || !b) {
            swofty::log("[career] standings rules: the hook failed");
            return false;
        }
        h_rebuild_championship = std::move(*a);
        h_rebuild_season = std::move(*b);
        const bool recounts = !guards::env_off(sr::ENV, v);
        if (!recounts)
            swofty::log("%s", guards::lines::off("[career] standings recount", sr::ENV, v).c_str());
        if (sr::armed(recounts, [] { return runtime::holds(RECOUNT); }))
            recount_rebuild = reinterpret_cast<RebuildChampionship_t *>(championship);
        swofty::log("[career] standings rules armed: a career season's rules go in before the game builds its standings");
        return true;
    }
};

constinit RulesGuard rules_guard;

class DropGuard final : public guards::OnDemandGuard {
protected:
    bool install() override
    {
        char v[16];
        if (guards::env_off("SWOFTY_STANDINGS_DROP", v)) {
            swofty::log("%s", guards::lines::off("[career] dropped scores", "SWOFTY_STANDINGS_DROP", v).c_str());
            return false;
        }
        if (!runtime::holds(DROPPED_SCORES))
            return false;
        uintptr_t recompute = runtime::find(S_RECOMPUTE, "career", "career"), cmp = runtime::find(S_COMPARE, "career", "career");
        if (!recompute || !cmp) {
            swofty::log("[career] dropped scores: not hooked: %s%s", recompute ? "" : "recompute ", cmp ? "" : "compare");
            return false;
        }
        compare = reinterpret_cast<Compare_t *>(cmp);
        auto h = safetyhook::InlineHook::create(reinterpret_cast<void *>(recompute), reinterpret_cast<void *>(&recompute_hook));
        if (!h) {
            swofty::log("[career] dropped scores: the hook failed");
            return false;
        }
        h_recompute = std::move(*h);
        swofty::log("[career] dropped scores armed (hook at base+0x%llx), first rule set",
                    (unsigned long long)(recompute - swofty::api->module_base()));
        return true;
    }
};

constinit DropGuard guard;

}

namespace runtime {

void standings_rules_setup() { rules_guard.arm(); }

bool standings_recount_frame()
{
    if (!recount_owed.load(std::memory_order_relaxed) || !era_career_points_written())
        return false;
    const uint64_t now = GetTickCount64();
    uint64_t since = now;
    const SwoftyCareer *c = career_table();
    if (!c || !in_team_hq(c, now, since) || !era_career_points_in())
        return false;
    const sr::List list = career_list(c);
    sr::Act act = sr::Act::wait;
    if (list.at) {
        std::lock_guard<std::mutex> hold(recount_lock);
        act = late.take(list, true);
        recount_owed = late.owed();
    }
    if (act == sr::Act::extras)
        swofty::log("[career] standings recount: the game built the standings before the season's points were in, with points "
                    "of its own on top; they stay as they are until it builds them again");
    if (act != sr::Act::rebuild)
        return false;
    swofty::log("[career] standings recount: the game built the standings before the season's points were in; it builds them "
                "once more, %llu ms after Team HQ's first update",
                (unsigned long long)(now - since));
    swofty::game::NeOptionalVec no_points{}, no_values{};
    std::vector<sd::PointsRound> before, after;
    const bool had = season_scores(list.at, before);
    const auto began = std::chrono::steady_clock::now();
    recount_rebuild(reinterpret_cast<void *>(list.at), &no_points, &no_values);
    swofty::log("[career] standings recount: built in %.1f ms",
                std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - began).count());
    if (!had || !season_scores(list.at, after))
        swofty::log("[career] standings recount: the drivers' points couldn't be read, so their order wasn't compared");
    else if (const std::string changed = sr::order_changes(before, after); !changed.empty())
        swofty::log("[career] standings recount: order changed by the recount: %s", changed.c_str());
    return true;
}

void standings_recount_unloaded()
{
    std::lock_guard<std::mutex> hold(recount_lock);
    late.unload();
    recount_owed = recount_rebuild && late.owed();
}

int standings_drop_set(const std::string &data_group, uint32_t best)
{
    if (best && !guard.arm())
        return SWOFTY_ASSET_LATE;
    std::lock_guard<std::mutex> hold(rules_lock);
    if (best)
        rules[data_group] = best;
    else
        rules.erase(data_group);
    swofty::log("[career] dropped scores: data group %s %s", data_group.c_str(),
                best ? ("counts the best " + std::to_string(best) + " results").c_str() : "counts every result");
    return SWOFTY_ASSET_OK;
}

}
