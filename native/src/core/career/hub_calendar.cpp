#include "core/runtime/runtime.hpp"

#include <swofty/game.hpp>
#include <swofty/mem.hpp>

#include <cstring>
#include <ctime>
#include <mutex>
#include <string>
#include <vector>

#include "core/apply/moments.hpp"
#include "core/career/career_entity.hpp"
#include "core/career/hub_calendar_logic.hpp"
#include "core/career/race_dates_warning_logic.hpp"
#include "core/guards/tracks/track_list_guard_logic.hpp"

// Career hub calendar diagnostic (hub_calendar_logic.hpp). When SessionStateCareerHub enters, the core logs the
// human's calendar activities running today and what the game's calendar check makes of them. When StateSession ends
// within FAST_END_MS of entering after the hub opened, it logs "[career] session ended <N> ms after start" with the
// current weekend and the calendar again. At career.hub (Team HQ) entered it logs the current weekend, as "[career]
// weekend already started, session never ran" when the weekend is past not started with no session complete, then
// "[career] Team HQ calendar" with today's calendar items and whether they keep Team HQ's Advance off.
// career.calendar.add_activity reports each contract event or secret meeting added, with its day and today. Reads
// only, every one guarded: the ScheduleComponent (current season, season over, seasons), the season's driver
// calendars, their activities and definitions through KB structs (L2), the clock through
// CareerTimeComponent.current_minutes, and the weekend through moments::career_weekend. A build whose game headers lack
// one of those fields fails to compile.
//
// The one write, the season break fix (hub_calendar_logic.hpp): as the hub opens, a started SeasonBreak or
// DynamicBreak listed ahead of a started race weekend running today, with nothing else the check weighs before that
// weekend, gets CalendarActivity.state 4 (Ignored), one "[career] season break over race weekend" line per item, and the calendar
// is logged again. It runs on the thread that sets the hub's status, before the hub's onStateUpdate reads the calendar.
// An item whose state no longer reads 1 or whose memory is not writable is left as it is. SWOFTY_HUB_BREAK_FIX=0 turns
// it off; the line then says the break is left.
//
// The second write, the finished weekend fix (hub_calendar_logic.hpp): at the first pass of the "session already ran"
// load loop, a started race weekend that decides the hub, whose weekend is complete in every session, with a race weekend
// not started that begins inside its days, gets CalendarActivity.state 2 (Completed), one "[career] finished race weekend
// over the next one" line, and the calendar is logged again. An item whose state no longer reads 1 or whose memory is not
// writable is left as it is. SWOFTY_HUB_OVERLAP_FIX=0 turns it off; the line then says the weekend is left.
//
// At every Team HQ entry the core logs today's calendar items and whether they keep Team HQ's Advance off. When the
// only items keeping it off are ignored breaks (hc::ended_breaks: the weekend the break ran over is done), each
// one's CalendarActivity.day moves back so the break ends the day before, one "[career] ignored season break over Team
// HQ" line per item, and the calendar is logged again. An item whose state or day no longer reads as read, or whose
// memory is not writable, is left; SWOFTY_HUB_BREAK_FIX=0 turns this off too.
//
// When the game decides a Driver Career's contract scene (career.contract.decide) and at each Team HQ entry, one
// "[career] contract at ..." line gives the player's contract record beside the current season (hc::contract_line),
// read from DriverCareerContractsManagerComponent's contract list; the decision's line ends with the scene chosen.
// Reads only, every one guarded.
//
// Last at each Team HQ entry comes one "[career] race dates" line: the rounds left, the dates left to race them on and
// the season the calendar and the championship are each in (hc::race_dates). When rounds are left without a date, the
// core looks again a few seconds later in the same visit (hub_calendar_tick) and, when that says the same, writes one
// "[career] race dates warning" line per state (race_dates_warning_logic.hpp). The game's own popup tells the player too,
// in the clear case only: one player, not My Team, not in a room, one season, no two weekends on a day, and the same
// shortage on an earlier visit of another day or game start, which race-dates-seen.txt keeps. SWOFTY_RACE_DATES_POPUP=0
// A calendar with no race weekend left is told at once, whoever plays it. SWOFTY_RACE_DATES_POPUP=0
// turns it off, =1 shows it for every warning (in a room to the host only). With two human drivers both their calendars are looked up by
// driver key. When every figure on them is the same, that is what is counted; otherwise the driver calendar with the most
// race weekends is, the line says why, and no warning is given. My Team has no driver calendars: there the line is counted
// from the team calendars and says so. SWOFTY_MY_TEAM_CALENDAR=1 lets the warning and the fixes above use the team
// calendar too; without it My Team gets the line only. All of it only reads the career;
// SWOFTY_RACE_DATES_CHECK=0 leaves it out.

namespace swofty::game {
struct ActivityDef;
struct CalendarActivity;
struct DriverCareerContractOwner;
struct DriverCareerContractsManagerComponent;
struct DriverContract;
struct CareerTimeComponent;
struct DriverCalendar;
struct ScheduleComponent;
struct ScheduleSeason;
}

namespace {

namespace g = swofty::game;
namespace hc = runtime::hub_calendar;
namespace race_dates_warning = runtime::race_dates_warning;
namespace mem = swofty::mem;

template <class...> constexpr bool missing_layout = false;

constexpr size_t MAX_SEASONS = 64;
constexpr size_t MAX_CALENDARS = 256;
constexpr const char *NO_PLAYER = "no single human driver";
constexpr const char *NO_DRIVER_CALENDARS = "the season's driver calendars do not read";

std::mutex lock;
hc::SessionWatch watch;
hc::AddLog adds;
std::mutex warning_lock;

race_dates_warning::Told &told()
{
    static race_dates_warning::Told warnings;
    return warnings;
}

race_dates_warning::Told &popped()
{
    static race_dates_warning::Told popups;
    return popups;
}

std::wstring sightings_path() { return runtime::under_swofty("race-dates-seen.txt"); }

race_dates_warning::Sightings &sightings()
{
    static race_dates_warning::Sightings all = [] {
        race_dates_warning::Sightings read;
        read.read(runtime::read_file(sightings_path(), size_t(1) << 20));
        return read;
    }();
    return all;
}

void keep_sightings()
{
    if (sightings().changed() && !runtime::write_file(sightings_path(), sightings().text()))
        swofty::log("[career] race dates: the visits seen could not be written");
}

const std::string &game_start()
{
    static const std::string id = std::to_string(GetCurrentProcessId()) + "-" + std::to_string(std::time(nullptr));
    return id;
}

race_dates_warning::SecondLook &second_look()
{
    static race_dates_warning::SecondLook look;
    return look;
}

bool read_raw(uint64_t at, void *out, size_t n, void *)
{
    if (!at || !mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(uintptr_t(at)), n);
    return true;
}

template <class T> T rd(uintptr_t a, T def = T{})
{
    T v{};
    return a && mem::read(a, v) ? v : def;
}

bool same_key(uint32_t a, uint32_t b) { return hc::same_owner(a, b); }

struct Snapshot {
    std::string stop;
    uint32_t driver = 0, season = 0;
    uint16_t day = 0;
    bool season_over = false;
    uintptr_t calendar = 0, season_at = 0;
    size_t total = 0;
    uint64_t state_offset = 0, day_offset = 0;
    hc::Layout layout{};
    hc::CalendarList drivers;
    hc::CalendarPick pick;
    bool team = false;
    std::string source;
    std::vector<hc::Item> today;
};

bool player_driver(uint32_t &driver)
{
    const SwoftyCareer *career = runtime::career_table();
    SwoftyCareerState s{};
    if (!career || !career->state || career->state(&s) != SWOFTY_ASSET_OK || !s.has_player)
        return false;
    driver = s.player_driver;
    return true;
}

uintptr_t component(const char *type)
{
    const SwoftyCareer *career = runtime::career_table();
    return reinterpret_cast<uintptr_t>(career && career->component ? career->component(type) : nullptr);
}

template <class T = g::CareerTimeComponent> bool today(uint16_t &day)
{
    if constexpr (requires(T *t) { t->current_minutes; }) {
        uintptr_t time = component("CareerTimeComponent");
        uint32_t minutes = 0;
        if (!time || !mem::read(time + offsetof(T, current_minutes), minutes))
            return false;
        day = uint16_t(minutes / hc::MINUTES_PER_DAY);
        return true;
    } else {
        static_assert(missing_layout<T>, "the game headers lack CareerTimeComponent.current_minutes");
        return false;
    }
}

template <class S = g::ScheduleComponent, class Z = g::ScheduleSeason, class C = g::DriverCalendar, class A = g::CalendarActivity,
          class D = g::ActivityDef>
Snapshot driver_snapshot(bool any_driver)
{
    Snapshot s;
    if constexpr (requires(S *x, Z *z, C *c, A *a, D *d) {
                      x->seasons_begin;
                      x->current_season;
                      x->season_over;
                      z->driver_calendars_begin;
                      c->activities_begin;
                      c->driver;
                      a->day;
                      a->state;
                      a->activity;
                      d->id;
                      d->type;
                      d->duration;
                  }) {
        mem::Trust trust(runtime::HEAP_TRUST_MS);
        if (!any_driver && !player_driver(s.driver))
            return s.stop = NO_PLAYER, s;
        uintptr_t schedule = component("ScheduleComponent");
        if (!schedule)
            return s.stop = "no ScheduleComponent", s;
        if (!today(s.day))
            return s.stop = "the career clock does not read", s;
        s.season = rd<uint32_t>(schedule + offsetof(S, current_season), UINT32_MAX);
        s.season_over = rd<uint8_t>(schedule + offsetof(S, season_over)) != 0;
        uintptr_t b = rd<uintptr_t>(schedule + offsetof(S, seasons_begin));
        uintptr_t e = rd<uintptr_t>(schedule + offsetof(S, seasons_end));
        if (!b || e <= b || (e - b) % sizeof(Z) || (e - b) / sizeof(Z) > MAX_SEASONS || s.season >= (e - b) / sizeof(Z))
            return s.stop = "the season records do not read", s;
        uintptr_t season = b + s.season * sizeof(Z);
        s.season_at = season;
        hc::Layout L{offsetof(C, activities_begin),
                     offsetof(C, activities_end),
                     offsetof(A, day),
                     offsetof(A, state),
                     offsetof(A, activity),
                     offsetof(D, id),
                     offsetof(D, type),
                     offsetof(D, duration)};
        s.state_offset = L.item_state;
        s.day_offset = L.item_day;
        s.layout = L;
        uintptr_t cb = rd<uintptr_t>(season + offsetof(Z, driver_calendars_begin));
        uintptr_t ce = rd<uintptr_t>(season + offsetof(Z, driver_calendars_end));
        if (!cb || ce <= cb || (ce - cb) % sizeof(C) || (ce - cb) / sizeof(C) > MAX_CALENDARS)
            return s.stop = NO_DRIVER_CALENDARS, s;
        if (any_driver) {
            s.drivers = {cb, ce, sizeof(C), offsetof(C, driver)};
            s.pick = hc::pick_calendar(s.drivers, nullptr, s.day, L, read_raw, nullptr);
            s.calendar = uintptr_t(s.pick.at);
        }
        for (uintptr_t c = cb; c < ce && !any_driver && !s.calendar; c += sizeof(C)) {
            uint32_t key = 0;
            if (mem::read(c + offsetof(C, driver), key) && same_key(key, s.driver))
                s.calendar = c;
        }
        if (!s.calendar)
            return s.stop = any_driver ? "no driver calendar reads" : "no driver calendar for the human driver", s;
        if (!hc::collect(s.calendar, s.day, L, read_raw, nullptr, s.today, &s.total))
            s.stop = "the calendar's activity list does not read";
        return s;
    } else {
        static_assert(missing_layout<S, Z, C, A, D>,
                      "the game headers lack a calendar field: ScheduleComponent.current_season or season_over, "
                      "CalendarActivity.state, ActivityDef.id or duration, or another field snapshot() reads");
        return s;
    }
}

bool career_now(SwoftyCareerState &s)
{
    const SwoftyCareer *career = runtime::career_table();
    return career && career->state && career->state(&s) == SWOFTY_ASSET_OK;
}

// My Team keeps no driver calendars, so its dates are looked for in the team calendars (hub_calendar_logic.hpp). With
// SWOFTY_MY_TEAM_CALENDAR=1 snapshot() returns that calendar, and the season break and weekend fixes write to its items,
// so it must be the only one with the player's team key.
bool take_team_calendar(Snapshot &s)
{
    SwoftyCareerState career{};
    bool my_team = career_now(career) && career.mode == SWOFTY_CAREER_MY_TEAM;
    if (!hc::looks_at_teams(my_team, s.stop == NO_DRIVER_CALENDARS))
        return false;
    s.team = true;
    mem::Trust trust(runtime::HEAP_TRUST_MS);
    hc::CalendarList list = hc::team_calendars(s.season_at, read_raw, nullptr);
    const uint32_t *team = career.has_player ? &career.player_team : nullptr;
    hc::CalendarPick p = hc::pick_calendar(list, team, s.day, s.layout, read_raw, nullptr);
    if (!p.at) {
        char why[192];
        snprintf(why, sizeof why, "%s, and of the season's %zu team calendars %zu read and none is of the player's team 0x%08x",
                 NO_DRIVER_CALENDARS, p.calendars, p.read, team ? *team : 0u);
        s.stop = why;
        return false;
    }
    s.calendar = uintptr_t(p.at);
    s.stop.clear();
    s.pick = p;
    s.source = hc::source_text("team", p, team ? hc::Source::player : hc::Source::fullest);
    return true;
}

bool my_team_calendar_on()
{
    static const bool on = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_MY_TEAM_CALENDAR", v, sizeof v);
        return n > 0 && n < sizeof v && !std::strcmp(v, "1");
    }();
    return on;
}

Snapshot snapshot(bool any_driver = false)
{
    Snapshot s = driver_snapshot(any_driver);
    if (!my_team_calendar_on() || !take_team_calendar(s))
        return s;
    if (!any_driver && s.pick.matches != 1) {
        s.calendar = 0;
        s.stop = std::to_string(s.pick.matches) + " team calendars have the player's team key";
        return s;
    }
    mem::Trust trust(runtime::HEAP_TRUST_MS);
    if (!hc::collect(s.calendar, s.day, s.layout, read_raw, nullptr, s.today, &s.total))
        s.stop = "the team calendar's activity list does not read";
    return s;
}

void log_items(const Snapshot &s)
{
    for (size_t i = 0; i < s.today.size(); ++i)
        swofty::log("[career]   item %zu/%zu: %s", i + 1, s.today.size(), hc::describe(s.today[i]).c_str());
}

std::string summary(const Snapshot &s)
{
    char b[192];
    snprintf(b, sizeof b, "day %u, season %u%s, %zu of %zu calendar items running today (driver 0x%08x, calendar 0x%llx)",
             unsigned(s.day), s.season, s.season_over ? " (over)" : "", s.today.size(), s.total, s.driver,
             static_cast<unsigned long long>(s.calendar));
    return b;
}

std::string decision(const Snapshot &s) { return hc::describe(hc::decide(s.today, s.season_over), s.today, s.season_over); }

std::string calendar(const Snapshot &s)
{
    if (!s.stop.empty() && s.today.empty())
        return "the calendar is not readable (" + s.stop + ")";
    return summary(s) + "; the calendar check reads: " + decision(s);
}

bool env_zero(const char *name)
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA(name, v, sizeof v);
    return n > 0 && n < sizeof v && !std::strcmp(v, "0");
}

bool break_fix_off()
{
    static const bool off = env_zero("SWOFTY_HUB_BREAK_FIX");
    return off;
}

bool overlap_fix_off()
{
    static const bool off = env_zero("SWOFTY_HUB_OVERLAP_FIX");
    return off;
}

bool race_dates_off()
{
    static const bool off = env_zero("SWOFTY_RACE_DATES_CHECK");
    return off;
}

const std::string &race_dates_popup_env()
{
    static const std::string value = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_RACE_DATES_POPUP", v, sizeof v);
        return std::string(n > 0 && n < sizeof v ? v : "");
    }();
    return value;
}

bool writable(uintptr_t p, size_t n)
{
    MEMORY_BASIC_INFORMATION mbi{};
    if (!p || VirtualQuery(reinterpret_cast<const void *>(p), &mbi, sizeof mbi) != sizeof mbi)
        return false;
    if (mbi.State != MEM_COMMIT || (mbi.Protect & PAGE_GUARD))
        return false;
    DWORD w = PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    return (mbi.Protect & w) && p + n <= reinterpret_cast<uintptr_t>(mbi.BaseAddress) + mbi.RegionSize;
}

bool ignore_break(const Snapshot &s, const hc::Item &it, const char *&how)
{
    uintptr_t at = uintptr_t(it.at + s.state_offset);
    uint8_t state = 0;
    if (break_fix_off())
        how = "left as it is (SWOFTY_HUB_BREAK_FIX=0)";
    else if (!s.state_offset || !mem::read(at, state) || state != hc::STARTED)
        how = "left as it is (its state no longer reads 1)";
    else if (!writable(at, sizeof state))
        how = "left as it is (not writable)";
    else {
        state = hc::IGNORED;
        std::memcpy(reinterpret_cast<void *>(at), &state, sizeof state);
        how = "set to ignored (state 4), so the race weekend decides";
        return true;
    }
    return false;
}

size_t fix_breaks(const Snapshot &s)
{
    hc::BreakFix f = hc::breaks_before_weekend(s.today, s.season_over);
    if (f.weekend < 0)
        return 0;
    const hc::Item &weekend = s.today[size_t(f.weekend)];
    size_t ignored = 0;
    for (size_t i : f.breaks) {
        const char *how = "";
        ignored += ignore_break(s, s.today[i], how);
        swofty::log("[career] season break over race weekend: %s runs over the race weekend days %u-%u (id %d) "
                    "that the session is in; %s",
                    hc::describe(s.today[i]).c_str(), unsigned(weekend.first), unsigned(weekend.last),
                    weekend.id == hc::NO_ID ? -1 : int(weekend.id), how);
    }
    return ignored;
}

std::string advance(const Snapshot &s)
{
    if (!s.stop.empty() && s.today.empty())
        return "Team HQ's Advance is not judged";
    return hc::describe_advance(s.today);
}

bool move_break(const Snapshot &s, const hc::Item &it, uint16_t first, const char *&how)
{
    uintptr_t state_at = uintptr_t(it.at + s.state_offset), day_at = uintptr_t(it.at + s.day_offset);
    uint8_t state = 0;
    uint16_t day = 0;
    if (break_fix_off())
        how = "left as it is (SWOFTY_HUB_BREAK_FIX=0)";
    else if (!s.state_offset || !s.day_offset || !mem::read(state_at, state) || state != hc::IGNORED || !mem::read(day_at, day) ||
             day != it.first)
        how = "left as it is (its state or day no longer reads as read)";
    else if (!writable(day_at, sizeof first))
        how = "left as it is (not writable)";
    else {
        std::memcpy(reinterpret_cast<void *>(day_at), &first, sizeof first);
        how = "moved back so it ends the day before";
        return true;
    }
    return false;
}

Snapshot team_hq_calendar()
{
    Snapshot s = snapshot();
    swofty::log("[career] Team HQ calendar: %s; %s", calendar(s).c_str(), advance(s).c_str());
    log_items(s);
    size_t moved = 0;
    for (const hc::BreakMove &m : hc::ended_breaks(s.today, s.day)) {
        const hc::Item &it = s.today[m.item];
        const char *how = "";
        moved += move_break(s, it, m.first, how);
        swofty::log("[career] ignored season break over Team HQ: %s keeps Team HQ's Advance off on day %u with no race "
                    "weekend running; to days %u-%u: %s",
                    hc::describe(it).c_str(), unsigned(s.day), unsigned(m.first), unsigned(m.first + (it.last - it.first)), how);
    }
    if (!moved)
        return s;
    Snapshot after = snapshot();
    swofty::log("[career] Team HQ calendar after the season break move: %s; %s", calendar(after).c_str(), advance(after).c_str());
    log_items(after);
    return after;
}

template <class M = g::DriverCareerContractsManagerComponent, class O = g::DriverCareerContractOwner, class K = g::DriverContract,
          class S = g::ScheduleComponent>
std::string contract_text(const char *at)
{
    if constexpr (requires(M *m, O *o, K *k, S *x) {
                      m->contract_owner;
                      m->schedule;
                      o->contracts_begin;
                      o->contracts_end;
                      k->team;
                      k->signed_day;
                      k->state;
                      k->active;
                      k->driver;
                      x->current_season;
                  }) {
        mem::Trust trust(runtime::HEAP_TRUST_MS);
        const SwoftyCareer *career = runtime::career_table();
        SwoftyCareerState state{};
        if (!career || !career->state || career->state(&state) != SWOFTY_ASSET_OK || state.mode != SWOFTY_CAREER_DRIVER)
            return {};
        std::string none = std::string("[career] contract at ") + at + ": ";
        if (!state.has_player)
            return none + NO_PLAYER;
        uintptr_t manager = component("DriverCareerContractsManagerComponent");
        uintptr_t owner = rd<uintptr_t>(manager ? manager + offsetof(M, contract_owner) : 0);
        uintptr_t b = rd<uintptr_t>(owner ? owner + offsetof(O, contracts_begin) : 0);
        uintptr_t e = rd<uintptr_t>(owner ? owner + offsetof(O, contracts_end) : 0);
        if (!b || e < b || (e - b) % 16 || (e - b) / 16 > 4096)
            return none + "the contract list does not read";
        uintptr_t record = 0;
        for (uintptr_t p = b; p < e && !record; p += 16) {
            uintptr_t at_record = rd<uintptr_t>(p + 8);
            uint32_t driver = 0;
            if (at_record && mem::read(at_record + offsetof(K, driver), driver) && same_key(driver, state.player_driver))
                record = at_record;
        }
        if (!record)
            return none + "no contract record for the player";
        uintptr_t schedule = rd<uintptr_t>(manager + offsetof(M, schedule));
        hc::Contract c;
        uint32_t season = 0;
        uint16_t day = 0;
        if (!schedule || !mem::read(schedule + offsetof(S, current_season), season) || !today(day) ||
            !mem::read(record + offsetof(K, team), c.team) || !mem::read(record + offsetof(K, signed_day), c.signed_day) ||
            !mem::read(record + offsetof(K, state), c.state) || !mem::read(record + offsetof(K, active), c.active) ||
            !mem::read(record + hc::CONTRACT_SEASONS, c.seasons) || !mem::read(record + hc::CONTRACT_END_SEASON, c.end_season))
            return none + "the contract record does not read";
        return hc::contract_line(at, c, state.player_team, season, day);
    } else {
        static_assert(missing_layout<M>, "the game headers lack the Driver Career contract records");
        return {};
    }
}

int championship_season()
{
    const SwoftyCareer *career = runtime::career_table();
    uintptr_t entity = career && career->entity ? reinterpret_cast<uintptr_t>(career->entity()) : 0;
    uintptr_t want = swofty::api && swofty::api->resolve ? swofty::api->resolve("vt_Career_Championship") : 0;
    if (!entity || !want)
        return -1;
    uintptr_t champ = rd<uintptr_t>(entity + offsetof(g::CareerEntity, current_championship));
    if (!champ || rd<uintptr_t>(champ) != want)
        return -1;
    uintptr_t b = rd<uintptr_t>(champ + offsetof(g::Championship, seasons_begin));
    uintptr_t e = rd<uintptr_t>(champ + offsetof(g::Championship, seasons_end));
    uint32_t index = rd<uint32_t>(champ + offsetof(g::Championship, season_index), UINT32_MAX);
    size_t count = b && e > b ? (e - b) / sizeof(g::ChampionshipSeasonEntry) : 0;
    return count <= MAX_SEASONS && index < count ? int(index) : -1;
}

struct Count {
    std::string stop;
    hc::RaceDates dates;
    uint32_t season = 0;
    uint16_t day = 0;
    int championship = -1;
    bool two_players = false, humans_agree = false, team = false;
    std::string source;
};

Count count_race_dates(Snapshot s)
{
    Count c;
    if (s.stop == NO_PLAYER) {
        c.two_players = true;
        s = snapshot(true);
    }
    if (!s.team)
        take_team_calendar(s);
    c.team = s.team;
    c.source = s.source;
    c.stop = s.stop;
    c.season = s.season;
    c.day = s.day;
    if (!c.stop.empty())
        return c;
    mem::Trust trust(runtime::HEAP_TRUST_MS);
    if (!hc::race_dates(s.calendar, s.day, s.layout, read_raw, nullptr, c.dates))
        c.stop = "the calendar's activity list does not read";
    if (c.two_players && !s.team) {
        hc::HumanCalendars h =
            hc::human_calendars(s.drivers, ::career::game::human_drivers(), s.day, s.layout, read_raw, nullptr);
        c.humans_agree = h.agree;
        if (h.agree)
            c.dates = h.dates[0];
        c.source = hc::source_text("driver", s.pick, h.agree ? hc::Source::humans : hc::Source::fullest) + hc::humans_text(h);
    }
    c.championship = championship_season();
    return c;
}

race_dates_warning::Seen look_at(const Count &c, const hc::Weekend &w)
{
    race_dates_warning::Seen seen;
    SwoftyCareerState career{};
    if (!c.stop.empty() || (c.two_players && !c.humans_agree) || !career_now(career))
        return seen;
    const race_dates_warning::Warning warning =
        race_dates_warning::judge(c.dates, w, c.season, c.championship, !c.two_players && !c.team);
    if (c.team && !my_team_calendar_on() && !warning.wiped)
        return seen;
    seen.career = career.key;
    seen.season = c.championship;
    seen.clear = race_dates_warning::clear_case(c.dates, c.season, c.championship, !c.two_players && !c.team);
    seen.weekends = c.dates.weekends;
    seen.day = c.day;
    seen.warning = warning;
    return seen;
}

void race_dates(const Snapshot &s, const hc::Weekend &w)
{
    if (race_dates_off())
        return;
    Count c = count_race_dates(s);
    if (!c.stop.empty())
        swofty::log("[career] race dates: not counted (%s)", c.stop.c_str());
    else
        swofty::log("%s%s", hc::race_dates_line(c.dates, w, c.day, c.season, c.championship).c_str(), c.source.c_str());
    std::lock_guard<std::mutex> g(warning_lock);
    race_dates_warning::Seen seen = look_at(c, w);
    if (seen.warning.kind == race_dates_warning::Kind::none && !seen.warning.unsure && !seen.career.empty()) {
        told().forget(seen.career);
        popped().forget(seen.career);
        sightings().forget(seen.career);
        keep_sightings();
    }
    second_look().look(GetTickCount64(), std::move(seen));
}

void warn_race_dates(const race_dates_warning::Seen &seen)
{
    namespace rw = race_dates_warning;
    if (runtime::online_career_guest())
        return;
    bool clear = seen.clear && !runtime::online_career_in_room();
    bool confirmed = false;
    if (clear)
        confirmed = sightings().confirms(
            seen.career, {seen.season, seen.warning.rounds, seen.weekends, seen.warning.without, seen.day, game_start()});
    else
        sightings().forget(seen.career);
    keep_sightings();
    const std::string &env = race_dates_popup_env();
    bool fresh = told().due(seen.career, seen.season, seen.warning);
    bool show = rw::popup_on(env, confirmed || seen.warning.wiped) && popped().due(seen.career, seen.season, seen.warning);
    if (!fresh && !show)
        return;
    const char *result = "the player was told";
    if (show) {
        rw::Text text = rw::text(seen.warning, runtime::game_language());
        if (runtime::popup_show(text.title, text.body, "swofty_core (race dates)") != SWOFTY_ASSET_OK) {
            told().forget(seen.career);
            popped().forget(seen.career);
            result = "the popup is not available";
        } else
            result = "the player is told";
    } else if (env == "0")
        result = "the popup is off (SWOFTY_RACE_DATES_POPUP=0)";
    else if (!rw::popup_on(env, clear))
        result = "no popup: two players, a room, My Team, two seasons or two race weekends on one day";
    else if (!rw::popup_on(env, confirmed))
        result = "no popup until a visit on another day or after a restart finds the same";
    swofty::log("[career] race dates warning: %s; %s", rw::describe(seen.warning).c_str(), result);
}

void opened()
{
    Snapshot s = snapshot();
    swofty::log("[career] hub opened: %s", calendar(s).c_str());
    log_items(s);
    if (!fix_breaks(s))
        return;
    Snapshot after = snapshot();
    swofty::log("[career] hub calendar after the season break fix: %s", calendar(after).c_str());
    log_items(after);
}

bool current_weekend(hc::Weekend &w)
{
    swofty_core::apply::moments::CareerWeekend m;
    if (!swofty_core::apply::moments::career_weekend(m))
        return false;
    w = {m.round, m.rounds, m.progress, m.current, m.sessions, m.complete, m.session, m.track, m.current_complete, m.to_come};
    return true;
}

void ended(uint64_t ms, uint64_t hub_ms, const char *how)
{
    hc::Weekend w;
    std::string weekend = current_weekend(w) ? hc::describe(w) : "the current weekend is not readable";
    Snapshot s = snapshot();
    swofty::log("[career] session ended %llu ms after start (%s; the career hub opened %llu ms after start): %s; %s",
                static_cast<unsigned long long>(ms), how, static_cast<unsigned long long>(hub_ms), weekend.c_str(),
                calendar(s).c_str());
    log_items(s);
}

bool complete_weekend(const Snapshot &s, const hc::Item &it, const char *&how)
{
    uintptr_t at = uintptr_t(it.at + s.state_offset);
    uint8_t state = 0;
    if (overlap_fix_off())
        how = "left as it is (SWOFTY_HUB_OVERLAP_FIX=0)";
    else if (!s.state_offset || !mem::read(at, state) || state != hc::STARTED)
        how = "left as it is (its state no longer reads 1)";
    else if (!writable(at, sizeof state))
        how = "left as it is (not writable)";
    else {
        state = hc::COMPLETED;
        std::memcpy(reinterpret_cast<void *>(at), &state, sizeof state);
        how = "set to completed (state 2), so the hub moves on";
        return true;
    }
    return false;
}

bool complete_overlap(const Snapshot &s, const hc::Weekend &w)
{
    hc::OverlapFix f = hc::finished_overlap(s.today, s.season_over, w);
    if (f.finished < 0)
        return false;
    const hc::Item &done = s.today[size_t(f.finished)], &next = s.today[size_t(f.next)];
    const char *how = "";
    bool set = complete_weekend(s, done, how);
    swofty::log(
        "[career] finished race weekend over the next one: %s is complete (round %u, %u of %u sessions) but still started "
        "while %s starts inside it; %s",
        hc::describe(done).c_str(), w.round, w.complete, w.sessions, hc::describe(next).c_str(), how);
    return set;
}

template <class C = g::DriverCalendar> bool calendar_driver(uintptr_t calendar, uint32_t &driver)
{
    if constexpr (requires(C *c) { c->driver; }) {
        return mem::read(calendar + offsetof(C, driver), driver);
    } else {
        (void)calendar, (void)driver;
        return false;
    }
}

template <class D = g::ActivityDef> uint8_t def_type(uintptr_t def)
{
    if constexpr (requires(D *d) { d->type; })
        return rd<uint8_t>(def + offsetof(D, type), 0xff);
    else
        return 0xff;
}

void more_weekends(const hc::Weekend &w)
{
    namespace tl = runtime::track_list_guard;
    static std::string last;
    uintptr_t schedule = component("ScheduleComponent");
    if (!schedule)
        return;
    mem::Trust trust(runtime::HEAP_TRUST_MS);
    size_t weekends = tl::race_weekends(schedule, [](uintptr_t at, auto &out) { return mem::read(at, out); });
    std::string group;
    char name[128] = {};
    if (auto t = runtime::career_content_table();
        t && t->data_group && t->data_group(nullptr, name, sizeof name) == SWOFTY_ASSET_OK)
        group = name;
    std::string line = hc::more_weekends_line(
        weekends, w, rd<uint32_t>(schedule + tl::SEASON_INDEX), tl::season_events(rd<uint32_t>(schedule + tl::SEASON_EVENTS)),
        tl::entries(rd<uintptr_t>(schedule + tl::CALENDAR_BEGIN), rd<uintptr_t>(schedule + tl::CALENDAR_END)), group,
        group.empty() ? std::string() : runtime::career_content_owner(group));
    if (line.empty() || line == last)
        return;
    last = line;
    swofty::log("%s", line.c_str());
}

}

namespace runtime {

void hub_calendar_flow(uint32_t hash, uint32_t to)
{
    bool start = hash == hc::SESSION && to == SWOFTY_FLOW_ENTERING;
    bool hub = hash == hc::HUB && to == SWOFTY_FLOW_ENTERING;
    bool exited = hash == hc::SESSION && (to == SWOFTY_FLOW_EXITING || to == SWOFTY_FLOW_NONE);
    bool unload = hash == hc::UNLOAD && to == SWOFTY_FLOW_ENTERING;
    if (!start && !hub && !exited && !unload)
        return;
    uint64_t now = GetTickCount64(), ms = 0, hub_ms = 0;
    bool fast = false;
    {
        std::lock_guard<std::mutex> g(lock);
        if (start)
            watch.started(now);
        else if (hub)
            watch.hub(now);
        else
            fast = watch.ended(now, ms, hub_ms);
    }
    if (hub)
        opened();
    else if (fast)
        ended(ms, hub_ms, exited ? "StateSession exited" : "StateUnloadSession began first");
}

void hub_calendar_team_hq()
{
    hc::Weekend w;
    if (!current_weekend(w))
        swofty::log("[career] Team HQ weekend: the current weekend is not readable");
    else if (hc::never_ran(w))
        swofty::log("[career] weekend already started, session never ran: %s", hc::describe(w).c_str());
    else
        swofty::log("[career] Team HQ weekend: %s", hc::describe(w).c_str());
    if (std::string line = contract_text("Team HQ"); !line.empty())
        swofty::log("%s", line.c_str());
    Snapshot calendar_now = team_hq_calendar();
    more_weekends(w);
    race_dates(calendar_now, w);
}

void hub_calendar_contract_decided(uint32_t link)
{
    if (!link)
        return;
    std::string line = contract_text("the contract decision");
    if (!line.empty())
        swofty::log("%s; decision: %s", line.c_str(), hc::contract_decision(link).c_str());
}

void hub_calendar_tick()
{
    uint64_t now = GetTickCount64();
    std::lock_guard<std::mutex> g(warning_lock);
    if (!second_look().due(now))
        return;
    SwoftyCareerState career{};
    hc::Weekend w;
    if (!career_now(career) || !career.hub || !current_weekend(w)) {
        second_look().cancel();
        return;
    }
    Count c = count_race_dates(snapshot());
    race_dates_warning::Seen seen = look_at(c, w);
    if (second_look().agrees(now, seen))
        warn_race_dates(seen);
    else if (c.stop.empty())
        swofty::log("%s; the second look differs", hc::race_dates_line(c.dates, w, c.day, c.season, c.championship).c_str());
}

bool hub_calendar_day(unsigned &day)
{
    mem::Trust trust(runtime::HEAP_TRUST_MS);
    uint16_t at = 0;
    if (!today(at))
        return false;
    day = at;
    return true;
}

std::string hub_calendar_now() { return calendar(snapshot()); }

void hub_calendar_load_loop()
{
    hc::Weekend w;
    bool known = current_weekend(w);
    std::string weekend = known ? hc::describe_loop(w) : "the current weekend is not readable";
    Snapshot s = snapshot();
    swofty::log("[career] load loop, first pass: %s; %s", weekend.c_str(), calendar(s).c_str());
    log_items(s);
    if (!known || !complete_overlap(s, w))
        return;
    Snapshot after = snapshot();
    swofty::log("[career] hub calendar after the finished weekend fix: %s", calendar(after).c_str());
    log_items(after);
}

void hub_calendar_added(void *calendar, const void *activity, uint32_t day)
{
    uint8_t type = def_type(reinterpret_cast<uintptr_t>(activity));
    if (!hc::logs_add(type))
        return;
    uint32_t key = 0, player = 0;
    bool known = calendar_driver(reinterpret_cast<uintptr_t>(calendar), key);
    bool mine = known && player_driver(player) && same_key(key, player);
    if (type == hc::CONTRACT_EVENT && !mine)
        return;
    {
        std::lock_guard<std::mutex> g(lock);
        if (!adds.fresh(reinterpret_cast<uintptr_t>(calendar), type, day))
            return;
    }
    uint16_t now = 0;
    bool clock = today(now);
    char when[32] = "unknown";
    if (clock)
        snprintf(when, sizeof when, "%u", unsigned(now));
    swofty::log("[career] calendar add: %s (0x%02x) on day %u, today %s, %s calendar 0x%llx (driver 0x%08x)", hc::type_name(type),
                type, day, when, mine ? "the human's" : "another",
                static_cast<unsigned long long>(reinterpret_cast<uintptr_t>(calendar)), key);
}

}
