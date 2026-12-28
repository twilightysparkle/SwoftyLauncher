#include "core/career/ops/rival.hpp"

#include <cstring>
#include <string>
#include <vector>

#include "core/career/ops/entrants.hpp"
#include "core/career/ops/ops_api.hpp"
#include "core/career/ops/rival_logic.hpp"
#include "core/career/ops/tables.hpp"
#include "core/frontend/view_state.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/runtime.hpp"

// The layouts read here are those the game's own walk over the lists uses
// (Game_Rivalry_StartForStatIds, 0x14124fad0 on the KB build, and
// Game_Rivalry_RebuildTeamPastRivalries, 0x14124fc90, instruction for
// instruction the same on Steam 1.0.145): the component holds its driver
// managers at +0xbd8 and its team managers at +0xbf8 as 0x10-byte elements with
// the manager at +8, a manager its owner's key at +0x78 and its rivalries at
// +0x18 as 0x10-byte elements with the rivalry first, a rivalry its type at
// +0x10, its finished flag at +0x1e and, for a driver's, the rival's key at
// +0x48.
namespace career::ops::live {

namespace {

constexpr uintptr_t kDriverManagers = offsetof(g::RivalManagerComponent, managers_begin), kTeamManagers = 0xbf8;
constexpr uintptr_t kElement = 0x10, kManagerInElement = 8;
constexpr uintptr_t kOwner = 0x78, kType = 0x10, kFinished = 0x1e, kRival = 0x48;
constexpr uintptr_t kComponentPointers[] = {0x210, 0x270, 0x278, 0xbc0};
// The call reads it unchecked on the way to the current weekend.
constexpr uintptr_t kSeasonExtra = 0x540;
constexpr size_t kMaxManagers = 64, kMaxRivalries = 64, kMaxWeekends = 64;

bool elements(uintptr_t vector, size_t most, std::vector<uintptr_t> &out)
{
    uintptr_t b = 0, e = 0;
    if (!mem::read(vector, b) || !mem::read(vector + sizeof b, e) || e < b || (e - b) % kElement || (e - b) / kElement > most)
        return false;
    out.clear();
    for (uintptr_t at = b; at < e; at += kElement)
        out.push_back(at);
    return true;
}

bool entries_of(uintptr_t manager, bool drivers, std::vector<rival::Entry> &out)
{
    std::vector<uintptr_t> at;
    if (!elements(manager + offsetof(g::RivalManager, current_rivalries_begin), kMaxRivalries, at))
        return false;
    for (uintptr_t element : at) {
        rival::Entry x;
        uint8_t finished = 0;
        if (!mem::read(element, x.at) || !x.at || !mem::read(x.at + kType, x.type) || !mem::read(x.at + kFinished, finished) ||
            (drivers && !mem::read(x.at + kRival, x.rival)))
            return false;
        x.finished = finished != 0;
        out.push_back(x);
    }
    return true;
}

bool managers(uintptr_t component_at, uintptr_t offset, std::vector<uintptr_t> &out)
{
    std::vector<uintptr_t> at;
    if (!elements(component_at + offset, kMaxManagers, at))
        return false;
    out.clear();
    for (uintptr_t element : at) {
        uintptr_t m = 0;
        if (!mem::read(element + kManagerInElement, m) || !m || !mem::object_like(m))
            return false;
        out.push_back(m);
    }
    return true;
}

// Every driver's and team's rivalries, for what the call ends besides the
// teammate ones.
std::vector<rival::Entry> all_entries(uintptr_t comp)
{
    std::vector<rival::Entry> out;
    std::vector<uintptr_t> list;
    for (uintptr_t offset : {kDriverManagers, kTeamManagers})
        if (managers(comp, offset, list))
            for (uintptr_t m : list)
                entries_of(m, offset == kDriverManagers, out);
    return out;
}

rival::State read_state(uintptr_t &comp)
{
    rival::State s;
    s.in_session = frontend::view::in_session();
    uintptr_t at = 0;
    uint32_t index = 0;
    g::Season season{};
    if (current_season(at, index) == SWOFTY_ASSET_OK && mem::read(at, season)) {
        auto wb = reinterpret_cast<uintptr_t>(season.weekends_begin), we = reinterpret_cast<uintptr_t>(season.weekends_end);
        size_t weekends = wb && we > wb && !((we - wb) % sizeof(void *)) ? (we - wb) / sizeof(void *) : 0;
        s.season_read = true;
        s.season = index;
        s.weekends = weekends <= kMaxWeekends ? static_cast<uint32_t>(weekends) : 0;
        s.weekend = season.current_weekend;
        uintptr_t extra = rdv<uintptr_t>(at + kSeasonExtra);
        s.season_extra = extra && mem::readable(extra, sizeof extra);
    }
    uintptr_t e = entity();
    comp = e ? component("k_Career_RivalManagerComponentDesc") : 0;
    std::vector<uintptr_t> list;
    std::vector<Row> rows;
    if (!comp || !managers(comp, kDriverManagers, list) || !entrant_rows(e, rows))
        return s;
    for (uintptr_t m : list) {
        rival::Tracker t;
        if (!mem::read(m + kOwner, t.owner) || !entries_of(m, true, t.entries))
            return s;
        s.trackers.push_back(std::move(t));
    }
    for (auto &r : rows)
        s.seats.push_back({driver_of(r.rec), r.rec.team_stat_id, has_car(r.rec)});
    s.lists_read = true;
    s.component_ready = true;
    for (uintptr_t offset : kComponentPointers)
        s.component_ready = s.component_ready && rdv<uintptr_t>(comp + offset) != 0;
    return s;
}

bool refresh_wanted()
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_TEAMMATE_RIVAL_REFRESH", v, sizeof v);
    return n == 1 && v[0] == '1';
}

bool career_key(std::string &out)
{
    const SwoftyCareer *c = runtime::career_table();
    SwoftyCareerState st{};
    if (!c || !c->state || c->state(&st) != SWOFTY_ASSET_OK || st.mode == SWOFTY_CAREER_NONE)
        return false;
    out.assign(st.key, strnlen(st.key, sizeof st.key));
    return true;
}

rival::Ledger &ledger()
{
    static rival::Ledger l;
    return l;
}

void say(const std::string &text) { swofty::log("[career] %s", text.c_str()); }

rival::Pending &pending()
{
    static rival::Pending p;
    return p;
}

void check(const std::string &moment, const std::string &career)
{
    uintptr_t comp = 0;
    rival::State s = read_state(comp);
    std::string where = rival::place(moment, s);
    std::string key = rival::weekend_key(career, s.season, s.weekend);
    if (ledger().taken(key))
        return;
    auto refresh = reinterpret_cast<g::Game_Rivalry_RebuildTeamPastRivalries_t *>(bind("Game_Rivalry_RebuildTeamPastRivalries"));
    rival::Decision d = rival::decide(s, refresh_wanted(), runtime::verified_build(), refresh != nullptr);
    if (d.act == rival::Act::Nothing && !d.why.empty()) {
        std::string line = "teammate rival (" + where + "): " + d.why;
        if (ledger().say(key + line))
            say(line);
        return;
    }
    labels();
    rival::Label drivers = [](uint32_t stat) { return driver_name(stat); }, teams = [](uint32_t stat) { return team_name(stat); };
    for (auto &x : d.left) {
        std::string line = rival::left_line(where, x, drivers, teams);
        if (ledger().say(key + line))
            say(line);
    }
    if (d.act == rival::Act::Nothing) {
        if (d.left.empty() && ledger().say(key + "/match"))
            say(rival::match_line(where, s, drivers, teams));
        return;
    }
    std::string outcome = d.act == rival::Act::Wait ? "not now: " + d.why : d.act == rival::Act::Report ? d.why : "refreshing";
    for (auto &x : d.stale) {
        std::string line = rival::stale_line(where, x, drivers, teams, outcome);
        if (d.act != rival::Act::Wait || ledger().say(key + line))
            say(line);
    }
    if (d.act == rival::Act::Wait)
        return;
    ledger().take(key);
    if (d.act != rival::Act::Refresh)
        return;
    auto before = all_entries(comp);
    refresh(reinterpret_cast<void *>(comp));
    for (auto &x : rival::ended_others(before, all_entries(comp)))
        say("teammate rival (" + where + "): the refresh also ended a rivalry of type " + std::to_string(x.type) +
            (rival::no_key(x.rival) ? std::string() : " with " + driver_name(x.rival >> 16)));
    uintptr_t again = 0;
    rival::State after = read_state(again);
    for (auto &t : after.trackers)
        for (auto &e : t.entries)
            if (e.type == rival::kTeammate) {
                const rival::Seat *seat = rival::seat_of(after.seats, e.rival);
                say("teammate rival (" + where + "): now " + driver_name(t.owner >> 16) + " has " +
                    rival::named(drivers, e.rival) + " of " + rival::named(teams, seat ? seat->team : rival::kNone) + " listed" +
                    (e.finished ? " (over)" : ""));
            }
}

} // namespace

void request_teammate_check(const char *moment)
{
    std::string career;
    if (career_key(career))
        pending().ask(moment, career);
}

void teammate_check_career_loaded() { pending().loaded(); }

void run_teammate_check()
{
    std::string career;
    auto now = [&] {
        career_key(career);
        return career;
    };
    rival::step(pending(), ledger(), on_flow_thread(), now, [&](const std::string &moment) { check(moment, career); });
}

} // namespace career::ops::live
