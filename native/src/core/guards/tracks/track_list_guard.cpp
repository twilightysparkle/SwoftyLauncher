#include "core/apply/moments.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/tracks/track_list_guard_logic.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <safetyhook.hpp>

#include <array>
#include <cstdint>
#include <mutex>
#include <string>
#include <vector>

// Career calendar track list guard (re/db/functions.tsv Career_ScheduleComponent_Load, Career_ScheduleComponent_Save).
//
// A career's schedule component (vtable 0x1456cdc80, the ScheduleComponent derived from vt_Game_TrackListComponent)
// keeps its calendar at +0x2a8: a vector of 0x28-byte event entries (begin +0x2b0, end +0x2b8) whose u8 event stat id
// sits at +8. Career_ScheduleComponent_Save writes it to the save as the array custom_track_list, one child per entry
// holding only that byte (track_event_id). Career_ScheduleComponent_Load clears the calendar and, for every stored
// byte, walks the career's event list ([[career+0xf58]+0x138], 0x28-byte rows) and pushes every row whose id equals the
// byte. The stock game has one event per id, so the calendar comes back as it was saved. Addon seasons and tracks add
// events that share ids (one per season at the same track), so each load pushes every event with the id once per
// stored entry, the next save writes all of them, and the calendar multiplies on every save and load. The save then
// asks SAVE_PROPERTY_BAG_TEMP for a child per entry until the pool is full (Ne_TempPool_ReportError <
// Ne_TempPool_Alloc < Ne_SaveObject_ReserveChildSlot from F1_25.exe+0x1272188), and the u16 child count wraps.
//
// site_Career_ScheduleComponent_TrackListPush is the push (rsi = the component, rbx = the matching event row, rbp =
// the event list's end, r13b = the stored id, r15 = the stored entry, rdi = the stored array). At an entry's first
// match the guard picks the one row that entry loads, out of the rows with its id that this load has not pushed yet, or
// the first match again when every such row is in the calendar (a track twice in one season with one event row). The
// event list is in date order and an id stored in one byte is shared by rows whose stat ids differ by 256, so the pick
// is the first row whose activity still has a race weekend on the career calendar, then the first. Once a load has
// passed over an earlier row this way, an entry with no such row takes the first one dated no earlier than the last
// pick. It
// sets rbx to that row and lets the push run; every other match of the entry continues the walk at
// site_Career_ScheduleComponent_TrackListNextRow, as a row with another id does. So each stored entry loads exactly
// one event and the calendar keeps its length across saves and loads.
//
// A save the game already blew up holds far more entries than the season has events. The bound is the larger of two
// counts. One is the event list length the component keeps at +0x2c8 (written by vt_Game_TrackListComponent slot 16
// from the default track list), which every schedule component of a loaded career holds as the full default list's
// length (24 in a 2026 career at the custom_track_list load, also for 16- and 10-race calendars; 2026-11-13 in game).
// The other is the race weekends the career already runs on: the RaceWeekend activities (ActivityDef type 0x0a) on the
// busiest driver calendar of the component's current season record (+0x428 into the 0x80-byte records at +0x410),
// which Career_ScheduleComponent_Load reads from the same save before custom_track_list, trusted when it is 1..64. The
// career clock stops at those activities and races Season.weekends[current_weekend] at each, and the daily tick
// (0x14126a1a0) refills them from this calendar, so a calendar cut below them leaves the season's last rounds without
// a race weekend and the season never completes (a 32-round season cut to 24 at a 2026-11-13 load). With neither
// count the bound is 64. Past the bound, each run of one id (one original entry, multiplied) reads as one entry and
// entries past the bound are dropped, so the calendar comes back to the season's length.
// site_Career_ScheduleComponent_TrackListEntryDone (after each stored entry) logs the load once its last entry is
// done, and site_Career_ScheduleComponent_TrackListSave logs the count a save writes when it changed for that component.
//
// SWOFTY_TRACK_LIST_GUARD=0 turns the guard off; the count lines stay.
//
// Two diagnostics for a season whose rounds outnumber its race weekends, which leaves it unfinishable or crashes
// Career's setWhereToNext on a missing current weekend. After a load whose calendar holds more events than the career
// calendar has race weekends, one line per event names its event row, date, activity and whether it has a race
// weekend. Game_Season_CompleteSeason, the game's end-of-season check, logs where the season stands when it is about to
// end it: the current weekend is the last one and complete, or there is no current weekend.
//
// The missing weekend guard. GameModeChampionship::setWhereToNext (0x1407ba8a0 on Steam 1.0.145, called as Team HQ is
// left) reads the current weekend's progress state with no null check. A season whose career calendar holds more race
// weekends than the championship has rounds still offers a race weekend after its last round, and with no current
// weekend the read faults on 0x23c. A null weekend there continues at the function's own branch that sets SessionExit
// to Team HQ, so nothing loads and nothing in the career changes. SWOFTY_MISSING_WEEKEND_GUARD=0 turns it off.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (career calendar track list guard)";
constexpr const char *LOG_MIXIN = "swofty_core.dll (career calendar track list log)";
constexpr const char *PUSH = "site_Career_ScheduleComponent_TrackListPush";
constexpr const char *NEXT_ROW = "site_Career_ScheduleComponent_TrackListNextRow";
constexpr const char *ENTRY_DONE = "site_Career_ScheduleComponent_TrackListEntryDone";
constexpr const char *SAVE = "site_Career_ScheduleComponent_TrackListSave";
constexpr const char *SEASON_MIXIN = "swofty_core.dll (career season completion log)";
constexpr const char *COMPLETE = "Game_Season_CompleteSeason";

namespace guards = swofty_core::guards;
namespace tl = runtime::track_list_guard;

uintptr_t next_row = 0;
bool guarded = false;
std::mutex lock;
tl::Load load;
std::vector<tl::Candidate> matches;
tl::SaveLog saves;
tl::CompletionLog completions;

using CompleteSeason = uint64_t (*)(uintptr_t, uint64_t, uint64_t, uint64_t);
CompleteSeason complete_season = nullptr;

template <class T> bool read_game(uintptr_t at, T &out) { return swofty::mem::read(at, out); }

size_t calendar_size(uintptr_t component)
{
    uint64_t begin = 0, end = 0;
    if (!swofty::mem::read(component + tl::CALENDAR_BEGIN, begin) || !swofty::mem::read(component + tl::CALENDAR_END, end))
        return 0;
    return tl::entries(begin, end);
}

size_t race_weekends(uintptr_t component)
{
    return tl::race_weekends(component, [](uintptr_t at, auto &out) { return read_game(at, out); });
}

void reset(tl::Load &into, uintptr_t component, size_t stored)
{
    uint32_t season = 0;
    swofty::mem::read(component + tl::SEASON_EVENTS, season);
    tl::reset(into, component, stored, tl::season_events(season), race_weekends(component));
    for (const tl::Weekend &w : tl::calendar_weekends(component, [](uintptr_t at, auto &out) { return read_game(at, out); }))
        into.unraced.push_back(w.id);
}

void track_list_push(SwoftyContext *c)
{
    size_t calendar = calendar_size(c->rsi);
    uint16_t stored = 0;
    swofty::mem::read(c->rdi + 0x10, stored);
    uint8_t id = uint8_t(c->r13);
    std::lock_guard<std::mutex> hold(lock);
    if (tl::fresh(load, c->rsi, calendar))
        reset(load, c->rsi, stored);
    if (!tl::enter(load, c->r15, id)) {
        c->rip = next_row;
        return;
    }
    matches.clear();
    for (uintptr_t row = c->rbx; row < c->rbp; row += tl::ENTRY) {
        uint8_t row_id = 0;
        if (!swofty::mem::read(row + 8, row_id))
            break;
        if (row_id != id)
            continue;
        tl::Candidate match{row};
        uint64_t def = 0;
        if (swofty::mem::read(row + tl::ENTRY_ACTIVITY, def) && def)
            swofty::mem::read(uintptr_t(def) + tl::DEF_ID, match.activity);
        swofty::mem::read(row + tl::ENTRY_DATE, match.date);
        matches.push_back(match);
    }
    uintptr_t pick = tl::choose(load, matches);
    if (!pick)
        c->rip = next_row;
    else
        c->rbx = pick;
}

void track_list_entry_done(SwoftyContext *c)
{
    uint16_t stored = 0;
    if (!swofty::mem::read(c->rdi + 0x10, stored) || !tl::last_entry(c->r15, stored))
        return;
    size_t loaded = calendar_size(c->rsi);
    tl::Load done;
    {
        std::lock_guard<std::mutex> hold(lock);
        done = tl::finish(load, c->rsi);
    }
    if (guarded && !done.component)
        reset(done, c->rsi, stored);
    swofty::log("%s", tl::load_line(c->rsi, stored, loaded, guarded ? &done : nullptr).c_str());
    for (const std::string &line : tl::mismatch_lines(c->rsi, [](uintptr_t at, auto &out) { return read_game(at, out); }))
        swofty::log("%s", line.c_str());
}

void track_list_save(SwoftyContext *c)
{
    size_t count = calendar_size(c->r14);
    {
        std::lock_guard<std::mutex> hold(lock);
        if (!saves.changed(c->r14, count))
            return;
    }
    swofty::log("%s", tl::save_line(c->r14, count).c_str());
}

uint64_t season_complete(uintptr_t entity, uint64_t b, uint64_t c, uint64_t d)
{
    std::string line;
    {
        std::lock_guard<std::mutex> hold(lock);
        line = completions.line(entity, [](uintptr_t at, auto &out) { return read_game(at, out); });
    }
    if (!line.empty())
        swofty::log("%s", line.c_str());
    return complete_season(entity, b, c, d);
}

const runtime::Sig S_CURRENT_WEEKEND_STATE{"site_Career_Championship_WhereToNextWeekendState",
                                           "49 8B 06 4C 89 F1 FF 90 90 00 00 00 83 B8 3C 02 00 00 02 0F 85",
                                           0x7baeab,
                                           runtime::Sig::addr,
                                           0,
                                           12,
                                           0};

constexpr uintptr_t WHERE_TO_NEXT_RETURN = 0x68;

safetyhook::MidHook h_weekend_state;
uintptr_t team_hq_exit = 0;
std::mutex watch_lock;
tl::ExitWatch watch;

void log_exit(const safetyhook::Context &c)
{
    uint8_t exit = 0xff;
    uintptr_t caller = 0, game = uintptr_t(GetModuleHandleW(nullptr));
    swofty::mem::read(c.rsi, exit);
    swofty::mem::read(c.rsp + WHERE_TO_NEXT_RETURN, caller);
    swofty::log("[career] missing weekend guard: SessionExit %s (%u), %s (%u) before setWhereToNext, going to eTEAM_HQ; "
                "called from game+0x%llx",
                tl::session_exit_name(exit), unsigned(exit), tl::session_exit_name(uint8_t(c.r15)), unsigned(uint8_t(c.r15)),
                static_cast<unsigned long long>(caller > game ? caller - game : 0));
}

void weekend_state(safetyhook::Context &c)
{
    if (c.rax)
        return;
    swofty::log("[career] missing weekend guard: the season has no current race weekend; back to Team HQ instead of "
                "faulting");
    log_exit(c);
    {
        std::lock_guard<std::mutex> hold(watch_lock);
        watch.fired(GetTickCount64());
    }
    c.rip = team_hq_exit;
}

uintptr_t weekend_state_site()
{
    const runtime::Sig &sig = S_CURRENT_WEEKEND_STATE;
    uintptr_t at = 0;
    at = swofty::api->scan(sig.section, sig.pattern, &at) == 1 && at ? at + sig.anchor : 0;
    std::array<uint8_t, tl::TEAM_HQ_EXIT_SPAN> before{};
    size_t back = at && swofty::mem::read(at - before.size(), before) ? tl::team_hq_exit_back(before.data(), before.size()) : 0;
    if (!back) {
        swofty::log("[career] missing weekend guard off: the weekend state read or its Team HQ branch is not found on "
                    "this build");
        return 0;
    }
    team_hq_exit = at - back;
    return at;
}

const guards::MidHookSpec weekend_spec{
    .name = "[career] missing weekend guard",
    .env = "SWOFTY_MISSING_WEEKEND_GUARD",
    .site = weekend_state_site,
    .destination = weekend_state,
    .hook = h_weekend_state,
    .armed = "a Team HQ exit with no current race weekend stays at Team HQ instead of faulting",
};

bool env_off()
{
    char v[16] = {};
    if (!guards::env_off("SWOFTY_TRACK_LIST_GUARD", v))
        return false;
    swofty::log(
        "[saves] career calendar track list guard off (SWOFTY_TRACK_LIST_GUARD=%s); the custom_track_list count lines stay", v);
    return true;
}

class TrackListGuard final : public guards::Guard {
public:
    TrackListGuard() : Guard(guards::CoreSetId::track_list_guard) {}

private:
    void build(std::vector<runtime::CoreMixins> &out) override
    {
        if (!env_off()) {
            next_row = swofty::api->resolve(NEXT_ROW);
            if (!next_row || !swofty::api->resolve(PUSH)) {
                next_row = 0;
                swofty::log("[saves] career calendar track list guard off: needs %s and %s, which this build does not resolve",
                            PUSH, NEXT_ROW);
            } else {
                guarded = true;
                out.push_back({MIXIN, {{PUSH, SWOFTY_MIXIN_SITE, 100, (void *)&track_list_push, nullptr}}});
            }
        }
        std::vector<SwoftyMixin> sites;
        if (swofty::api->resolve(ENTRY_DONE))
            sites.push_back({ENTRY_DONE, SWOFTY_MIXIN_SITE, 100, (void *)&track_list_entry_done, nullptr});
        if (swofty::api->resolve(SAVE))
            sites.push_back({SAVE, SWOFTY_MIXIN_SITE, 100, (void *)&track_list_save, nullptr});
        if (sites.empty()) {
            swofty::log("[saves] custom_track_list count lines off: needs %s or %s, which this build does not resolve",
                        ENTRY_DONE, SAVE);
        } else {
            out.push_back({LOG_MIXIN, std::move(sites)});
        }
        if (swofty::api->resolve(COMPLETE))
            out.push_back(
                {SEASON_MIXIN, {{COMPLETE, SWOFTY_MIXIN_WRAP, 100, (void *)&season_complete, (void **)&complete_season}}});
        else
            swofty::log("[saves] career season completion log off: needs %s, which this build does not resolve", COMPLETE);
    }

    void settle() override
    {
        guards::install_mid_hook(weekend_spec);
        if (guarded) {
            guarded = runtime::core_mixins_active(MIXIN);
            swofty::log("[saves] career calendar track list guard %s",
                        guards::install_state(guarded, "armed: each stored custom_track_list entry loads one event instead "
                                                       "of every event with its id"));
        }
        if (offered_set(LOG_MIXIN) && !runtime::core_mixins_active(LOG_MIXIN))
            swofty::log("[saves] custom_track_list count lines %s", guards::NOT_INSTALLED);
        if (offered_set(SEASON_MIXIN) && !runtime::core_mixins_active(SEASON_MIXIN))
            swofty::log("[saves] career season completion log %s", guards::NOT_INSTALLED);
    }
};

TrackListGuard guard;

}

namespace runtime {

void weekend_exit_flow(uint32_t to, const char *name)
{
    if (to != SWOFTY_FLOW_ENTERING)
        return;
    {
        std::lock_guard<std::mutex> hold(watch_lock);
        if (!watch.entering(name))
            return;
    }
    swofty::log("[career] missing weekend guard: next flow state %s", name);
}

void session_load_without_weekend(const std::string &mode)
{
    swofty_core::apply::moments::CareerWeekend weekend;
    if (!tl::career_mode(mode) || swofty_core::apply::moments::career_weekend(weekend))
        return;
    uint64_t fired = 0;
    {
        std::lock_guard<std::mutex> hold(watch_lock);
        fired = watch.fired_ms;
    }
    swofty::log("[career] session load with no current weekend (%s): %s; %s; %s", mode.c_str(), standings_place().c_str(),
                hub_calendar_now().c_str(), tl::exit_origin(fired, GetTickCount64()).c_str());
}

}
