#pragma once
#include <algorithm>
#include <compare>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

// Career hub calendar diagnostic without the game. SessionStateCareerHub's onStateUpdate (0x142d51f70) leaves for
// Team HQ when the career calendar check 0x141265170 answers {1, valid}: it collects the human's calendar activities
// running today (Career_Collect_ActivitiesByStage 0x1407c6380: first day <= today <= last day, the list is sorted by
// first day) and the first one in state 1 whose type is in DECIDING_TYPES picks the answer from the table at
// 0x1456d0b20 (RaceWeekend stays, PressInterview 2, EndSeason 3, every other type Team HQ). No such activity is
// Team HQ too, and a season that is over answers 3 without the walk. The collector also drops one activity class by
// RTTI, which the core can't tell apart, so each item carries its vtable.
//
// The season break fix: the stock 2026 season event list keeps season_break_2026 (activity_season_break, a 15-day
// SeasonBreak) on 27 July, the day after the stock Hungary weekend. A calendar with a round that starts from 28 July to
// 10 August (Historical Calendar 1.4.8's 30 July round in 2016, 2017, 2019 to 2022, 2024 and 2025) starts that weekend
// inside the break. The break starts first, so it comes first in the list, decides Team HQ on every session of the
// weekend, and the game crashes leaving it. breaks_before_weekend names the started breaks ahead of a started race
// weekend running today; the core sets them to 4, Ignored, the state Career_Calendar_IgnoreActivitiesInRange
// 0x1412682d0 gives a SeasonBreak inside a dynamic break, so the weekend decides. A started break's own start hook
// (ScheduleEntry vt+0x78) does nothing, so there is nothing to undo.
//
// The game's own DynamicBreak does the same to a round added into the gap it fills (Career Mode Editor's Add Round
// into a shortened calendar): it starts first and the weekend days later opens inside it. Both kinds are breaks here.
//
// The ignored break then keeps Team HQ's Advance off once the weekend is over: Career_TeamHqAdvance_PopulateButtons
// 0x1422c5900 sets canAdvance (vm+0x758) false when any activity running today (the same collector) has a definition
// of type EndSeason, RaceWeekend, DynamicBreak or SeasonBreak, whatever its state, and
// Game_TeamHQAdvanceViewModel_PressAdvance 0x1422c6860 does nothing without canAdvance. The stock break flow
// (team_hq_advance_season_break_message, 0x1422cd9a0 -> Career_Timeline_ProcessKind0Entries 0x14128b310) only starts
// breaks in state 0, so nothing moves the clock out of a break in state 4. ended_breaks names the ignored season
// breaks that alone keep Advance off on a Team HQ day; the core moves each one's day back so it ends the day before.
//
// The overlapping weekend fix: an add-on calendar (F2 Revamp) can start a second race weekend inside the first. The
// first weekend's own object finishes (Weekend.progress_state complete, every session complete) but its calendar item
// stays started, because the item's finish (Career_ScheduleEntry_Finish 0x1412ce6c0, state 2 completed) never ran. The
// check keeps answering "stay in the hub" for it, StateLoadSession finds the race already ran, and the game loads the
// same session again on every pass. finished_overlap names the started race weekend that decides, its weekend complete,
// with another race weekend not started (state 0) starting inside its days; the core sets it to 2, Completed, the state
// the game's finish writes, so the check no longer weighs it.
//
// A career session enters SessionStateCareerHub right after StateSession enters and leaves it in the same
// millisecond, healthy or not. The tell of the stuck-weekend crash is StateSession itself ending within FAST_END_MS of
// its start after the hub opened; SessionWatch reports that. A weekend whose progress state is past not started with
// no session complete is one the game saved as started without a session run (never_ran).
//
// Race dates: a career can have rounds left with no date to race them on; the game then runs on to the next season's
// first day and starts the round there. race_dates counts the dates the game would still stop at: race weekends of the
// season's own calendar that have not started (state 0), begin today or later and inside the season, one per day. A
// season's calendar holds StartSeason on its first day and EndSeason on its last. The rest is counted apart, so a log
// shows why a date does not count. The season the championship is in and the season the calendar is in are two
// counters; race_dates_line says when they differ. running and waiting are the race weekends whose days include today,
// started and not started: race_dates_warning_logic.hpp gives the player the benefit of the doubt with them.

namespace runtime::hub_calendar {

constexpr uint32_t djb2(const char *s)
{
    uint32_t h = 5381;
    for (; *s; ++s)
        h = h * 33 + static_cast<uint8_t>(*s);
    return h;
}

constexpr uint32_t HUB = djb2("SessionStateCareerHub");
static_assert(HUB == 0x42843edbu, "state name hashing drifted");
constexpr uint32_t SESSION = djb2("StateSession");
static_assert(SESSION == 0x1505f42au, "state name hashing drifted");
constexpr uint32_t UNLOAD = djb2("StateUnloadSession");
static_assert(UNLOAD == 0xd432de2du, "state name hashing drifted");

constexpr uint64_t FAST_END_MS = 2000;
constexpr uint32_t WEEKEND_NOT_STARTED = 0;
constexpr uint32_t WEEKEND_IN_PROGRESS = 1;
constexpr uint32_t WEEKEND_COMPLETE = 2;
constexpr uint32_t MINUTES_PER_DAY = 1440;
constexpr size_t MAX_ITEMS = 512;
constexpr uint64_t SLOT_SIZE = 16;
constexpr uint64_t SLOT_ITEM = 8;
constexpr uint8_t END_SEASON = 0x05;
constexpr uint8_t RACE_WEEKEND = 0x0a;
constexpr uint8_t DYNAMIC_BREAK = 0x0b;
constexpr uint8_t START_SEASON = 0x0e;
constexpr uint8_t SEASON_BREAK = 0x0c;
constexpr uint8_t CONTRACT_EVENT = 0x0f;
constexpr uint8_t SECRET_MEETING = 0x10;
constexpr uint8_t TYPE_COUNT = 0x23;
constexpr uint64_t DECIDING_TYPES = 0x7ffffbebbull;
constexpr uint16_t NO_ID = 0xffff;
constexpr uint8_t STARTED = 1;
constexpr uint8_t COMPLETED = 2;
constexpr uint8_t IGNORED = 4;

inline constexpr const char *TYPE_NAMES[TYPE_COUNT] = {"ContractDriverRenewal",
                                                       "ContractTeamRenewal",
                                                       "ContractTransferWindow",
                                                       "CarReveal",
                                                       "GridReveal",
                                                       "EndSeason",
                                                       "FreeTime",
                                                       "Invitational",
                                                       "NoActivity",
                                                       "PressInterview",
                                                       "RaceWeekend",
                                                       "DynamicBreak",
                                                       "SeasonBreak",
                                                       "SponsorRenewal",
                                                       "StartSeason",
                                                       "NCSContractRenewal",
                                                       "NSCSSM",
                                                       "YDScout",
                                                       "YDContractRenewal",
                                                       "YDSigned",
                                                       "SlidingScaleRefresh",
                                                       "ContractSponsorResponse",
                                                       "ContractNegotiation",
                                                       "ContractFinalOffer",
                                                       "CostCapBudget",
                                                       "CostCapInfo",
                                                       "CostCapBreachingCap",
                                                       "DriverContractWindowOpen",
                                                       "DriverContractAITeamApproach",
                                                       "DriverContractAccepted",
                                                       "DriverContractDeclined",
                                                       "DriverContractTalks",
                                                       "DriverContractSecretDriverApproach",
                                                       "DriverContractAISignedDriver",
                                                       "DriverContractTalksReminder"};

inline const char *type_name(uint8_t t) { return t < TYPE_COUNT ? TYPE_NAMES[t] : "unknown"; }

struct Item {
    uint64_t at = 0, vtable = 0, def = 0;
    uint16_t first = 0, last = 0, id = NO_ID;
    uint8_t type = 0xff, state = 0;
};

struct Layout {
    uint64_t list_begin, list_end;
    uint64_t item_day, item_state, item_def;
    uint64_t def_id, def_type, def_duration;
};

using Read = bool (*)(uint64_t at, void *out, size_t n, void *user);

template <class T> bool get(Read rd, void *user, uint64_t at, T &out) { return at && rd(at, &out, sizeof(T), user); }

inline bool running(const Item &i, uint16_t day) { return i.first <= day && day <= i.last; }

inline bool deciding(uint8_t type) { return type < TYPE_COUNT && ((DECIDING_TYPES >> type) & 1); }

inline bool logs_add(uint8_t type) { return type == CONTRACT_EVENT || type == SECRET_MEETING; }

// An item the calendar check weighs: started, with a definition that has an id, of a deciding type.
inline bool counts(const Item &i) { return i.state == STARTED && i.def && i.id != NO_ID && deciding(i.type); }

enum class Verdict : uint8_t { stay = 0, team_hq = 1, press = 2, season_end = 3 };

inline Verdict verdict_of(uint8_t type)
{
    return type == RACE_WEEKEND ? Verdict::stay
           : type == 0x09       ? Verdict::press
           : type == 0x05       ? Verdict::season_end
                                : Verdict::team_hq;
}

inline const char *verdict_name(Verdict v)
{
    switch (v) {
    case Verdict::stay:
        return "stay in the hub";
    case Verdict::team_hq:
        return "go to Team HQ";
    case Verdict::press:
        return "go to the press interview";
    case Verdict::season_end:
        return "go to the end of the season";
    }
    return "?";
}

struct Decision {
    Verdict verdict = Verdict::team_hq;
    int by = -1;
};

inline Decision decide(const std::vector<Item> &today, bool season_over)
{
    if (season_over)
        return {Verdict::season_end, -1};
    for (size_t i = 0; i < today.size(); ++i)
        if (counts(today[i]))
            return {verdict_of(today[i].type), int(i)};
    return {Verdict::team_hq, -1};
}

inline bool is_break(uint8_t type) { return type == SEASON_BREAK || type == DYNAMIC_BREAK; }

// The started breaks listed ahead of the first started race weekend running today (breaks, in list order) and
// that weekend (weekend), when every item the check weighs before the weekend is a break. Nothing to do (no
// breaks, weekend -1) otherwise, and when the season is over.
struct BreakFix {
    std::vector<size_t> breaks;
    int weekend = -1;
};

inline BreakFix breaks_before_weekend(const std::vector<Item> &today, bool season_over)
{
    BreakFix f;
    if (season_over)
        return f;
    for (size_t i = 0; i < today.size(); ++i) {
        const Item &it = today[i];
        if (!counts(it))
            continue;
        if (it.type == RACE_WEEKEND) {
            if (!f.breaks.empty())
                f.weekend = int(i);
            return f;
        }
        if (!is_break(it.type))
            return {};
        f.breaks.push_back(i);
    }
    return {};
}

inline bool blocks_advance(uint8_t type)
{
    return type == END_SEASON || type == RACE_WEEKEND || type == DYNAMIC_BREAK || type == SEASON_BREAK;
}

// The first item running today that keeps Team HQ's Advance off, or -1.
inline int advance_blocker(const std::vector<Item> &today)
{
    for (size_t i = 0; i < today.size(); ++i)
        if (today[i].def && today[i].id != NO_ID && blocks_advance(today[i].type))
            return int(i);
    return -1;
}

inline std::string describe_advance(const std::vector<Item> &today)
{
    int b = advance_blocker(today);
    if (b < 0)
        return "Team HQ's Advance is on (nothing running today keeps it off)";
    char s[96];
    snprintf(s, sizeof s, "Team HQ's Advance is off (item %d, %s, keeps it off)", b + 1, type_name(today[size_t(b)].type));
    return s;
}

// An ignored break that alone keeps Advance off (item) and the first day that makes it end the day before
// today (first).
struct BreakMove {
    size_t item = 0;
    uint16_t first = 0;
};

// Every item keeping Advance off on day is a break in state 4 that fits in the days before today: each one, with its
// new first day. Empty otherwise: a race weekend, the end of the season or a break in another state still running
// today is left to the game.
inline std::vector<BreakMove> ended_breaks(const std::vector<Item> &today, uint16_t day)
{
    std::vector<BreakMove> out;
    for (size_t i = 0; i < today.size(); ++i) {
        const Item &it = today[i];
        if (!it.def || it.id == NO_ID || !blocks_advance(it.type))
            continue;
        uint16_t length = uint16_t(it.last - it.first + 1);
        if (!is_break(it.type) || it.state != IGNORED || it.last < it.first || length > day)
            return {};
        out.push_back({i, uint16_t(day - length)});
    }
    return out;
}

inline bool read_item(uint64_t at, const Layout &L, Read rd, void *user, Item &out)
{
    out = Item{};
    out.at = at;
    if (!get(rd, user, at, out.vtable) || !get(rd, user, at + L.item_day, out.first))
        return false;
    get(rd, user, at + L.item_state, out.state);
    out.last = out.first;
    if (get(rd, user, at + L.item_def, out.def) && out.def) {
        uint16_t duration = 0;
        get(rd, user, out.def + L.def_id, out.id);
        get(rd, user, out.def + L.def_type, out.type);
        if (get(rd, user, out.def + L.def_duration, duration) && duration)
            out.last = uint16_t(out.first + duration - 1);
    }
    return true;
}

// The calendar's activities running on day, in calendar order; false when the list itself doesn't read.
inline bool collect(uint64_t calendar, uint16_t day, const Layout &L, Read rd, void *user, std::vector<Item> &out,
                    size_t *total = nullptr)
{
    out.clear();
    uint64_t b = 0, e = 0;
    if (!get(rd, user, calendar + L.list_begin, b) || !get(rd, user, calendar + L.list_end, e) || !b || e < b ||
        (e - b) % SLOT_SIZE || (e - b) / SLOT_SIZE > MAX_ITEMS)
        return false;
    if (total)
        *total = size_t((e - b) / SLOT_SIZE);
    for (uint64_t slot = b; slot < e; slot += SLOT_SIZE) {
        uint64_t at = 0;
        Item it;
        if (!get(rd, user, slot + SLOT_ITEM, at) || !at || !read_item(at, L, rd, user, it))
            continue;
        if (it.first > day)
            break;
        if (running(it, day))
            out.push_back(it);
    }
    return true;
}

inline std::string describe(const Item &i)
{
    char b[224];
    snprintf(b, sizeof b, "%s (0x%02x) days %u-%u state %u id %d at 0x%llx vt 0x%llx", type_name(i.type), i.type,
             unsigned(i.first), unsigned(i.last), unsigned(i.state), i.id == NO_ID ? -1 : int(i.id),
             static_cast<unsigned long long>(i.at), static_cast<unsigned long long>(i.vtable));
    return b;
}

inline std::string describe(const Decision &d, const std::vector<Item> &today, bool season_over)
{
    std::string s = verdict_name(d.verdict);
    if (season_over)
        return s + " (the season is over)";
    if (d.by < 0)
        return s + " (no running activity decides)";
    char b[96];
    snprintf(b, sizeof b, " (item %d, %s, decides)", d.by + 1, type_name(today[size_t(d.by)].type));
    return s + b;
}

// One session from StateSession entering to its end: ended() reports a session whose career hub opened and that
// ended within FAST_END_MS of its start, with the milliseconds from the start to the end and to the hub.
class SessionWatch {
public:
    void started(uint64_t now)
    {
        start_ = now;
        open_ = true;
        hub_ = false;
    }

    void hub(uint64_t now)
    {
        if (!open_ || hub_)
            return;
        hub_ = true;
        hub_at_ = now;
    }

    bool ended(uint64_t now, uint64_t &ms, uint64_t &hub_ms)
    {
        if (!open_)
            return false;
        open_ = false;
        ms = now >= start_ ? now - start_ : 0;
        hub_ms = hub_at_ >= start_ ? hub_at_ - start_ : 0;
        return hub_ && ms < FAST_END_MS;
    }

private:
    uint64_t start_ = 0, hub_at_ = 0;
    bool open_ = false, hub_ = false;
};

// The current championship weekend as the core reads it (moments::career_weekend).
struct Weekend {
    uint32_t round = 0, rounds = 0, progress = 0, current = 0, sessions = 0, complete = 0;
    std::string session, track;
    bool current_complete = false;
    uint32_t to_come = 0;
};

inline bool never_ran(const Weekend &w) { return w.sessions && w.progress != WEEKEND_NOT_STARTED && w.complete == 0; }

inline bool sessions_done(const Weekend &w) { return w.sessions && w.progress == WEEKEND_COMPLETE && w.complete >= w.sessions; }

// The started race weekend that decides the hub (finished) and the not started race weekend starting inside its days
// (next); -1 for both when the weekend is not done, the season is over, another item decides or no weekend overlaps.
struct OverlapFix {
    int finished = -1;
    int next = -1;
};

inline OverlapFix finished_overlap(const std::vector<Item> &today, bool season_over, const Weekend &w)
{
    OverlapFix f;
    if (!sessions_done(w))
        return f;
    Decision d = decide(today, season_over);
    if (d.by < 0 || today[size_t(d.by)].type != RACE_WEEKEND)
        return f;
    const Item &done = today[size_t(d.by)];
    for (size_t i = 0; i < today.size(); ++i) {
        const Item &it = today[i];
        if (int(i) == d.by || it.type != RACE_WEEKEND || it.state != 0 || !it.def || it.id == NO_ID)
            continue;
        if (it.first >= done.first && it.first <= done.last)
            return {d.by, int(i)};
    }
    return f;
}

inline std::string progress_name(uint32_t p)
{
    if (p == WEEKEND_NOT_STARTED)
        return "not started";
    if (p == WEEKEND_IN_PROGRESS)
        return "in progress";
    if (p == WEEKEND_COMPLETE)
        return "complete";
    return "progress state " + std::to_string(p);
}

inline std::string describe(const Weekend &w)
{
    auto n = [](uint32_t v) { return std::to_string(v); };
    std::string s = "round " + n(w.round) + "/" + n(w.rounds) + ", weekend " + progress_name(w.progress);
    if (w.sessions)
        s += ", current session " + n(w.current + 1) + " of " + n(w.sessions) + " (" +
             (w.session.empty() ? "unknown" : w.session) + "), " + n(w.complete) + " of " + n(w.sessions) + " sessions complete";
    else
        s += ", its sessions do not read";
    return s + ", track " + (w.track.empty() ? "unknown" : w.track);
}

inline std::string describe_loop(const Weekend &w)
{
    auto n = [](uint32_t v) { return std::to_string(v); };
    std::string s = "round " + n(w.round) + "/" + n(w.rounds) + ", Weekend.progress_state " + n(w.progress) + " (" +
                    progress_name(w.progress) + ")";
    if (!w.sessions)
        return s + ", its sessions do not read";
    return s + ", current_session " + n(w.current) + " of " + n(w.sessions) + " (" + (w.session.empty() ? "unknown" : w.session) +
           ") completion " + (w.current_complete ? "complete" : "not complete") + ", " + n(w.complete) + " of " + n(w.sessions) +
           " sessions complete";
}

// One line per added activity of the logged types, not one per identical repeat (the daily tick adds the contract
// event to every calendar).
class AddLog {
public:
    bool fresh(uint64_t calendar, uint8_t type, uint32_t day)
    {
        if (calendar == calendar_ && type == type_ && day == day_)
            return false;
        calendar_ = calendar, type_ = type, day_ = day;
        return true;
    }

private:
    uint64_t calendar_ = 0;
    uint8_t type_ = 0;
    uint32_t day_ = UINT32_MAX;
};

struct RaceDay {
    uint16_t first = 0, last = 0;
    uint8_t state = 0;

    auto operator<=>(const RaceDay &) const = default;
};

// dates holds every race weekend in day order.
struct RaceDates {
    size_t weekends = 0, left = 0, begun = 0, past = 0, outside = 0, same_day = 0, unknown = 0;
    size_t later = 0, begun_today = 0, waiting_today = 0;
    int first = -1, last = -1;
    std::vector<RaceDay> dates;

    bool operator==(const RaceDates &) const = default;
};

inline bool race_dates(uint64_t calendar, uint16_t day, const Layout &L, Read rd, void *user, RaceDates &out)
{
    out = RaceDates{};
    uint64_t b = 0, e = 0;
    if (!get(rd, user, calendar + L.list_begin, b) || !get(rd, user, calendar + L.list_end, e) || !b || e < b ||
        (e - b) % SLOT_SIZE || (e - b) / SLOT_SIZE > MAX_ITEMS)
        return false;
    std::vector<Item> weekends;
    for (uint64_t slot = b; slot < e; slot += SLOT_SIZE) {
        uint64_t at = 0;
        Item it;
        if (!get(rd, user, slot + SLOT_ITEM, at) || !at || !read_item(at, L, rd, user, it) || !it.def || it.id == NO_ID ||
            it.type >= TYPE_COUNT)
            out.unknown++;
        else if (it.type == RACE_WEEKEND)
            weekends.push_back(it);
        else if (it.type == START_SEASON)
            out.first = out.first < 0 ? int(it.first) : std::min(out.first, int(it.first));
        else if (it.type == END_SEASON)
            out.last = std::max(out.last, int(it.last));
    }
    out.weekends = weekends.size();
    std::vector<uint16_t> days;
    for (const Item &it : weekends) {
        out.dates.push_back({it.first, it.last, it.state});
        bool today = it.first <= day && it.last >= day;
        out.begun_today += today && it.state != 0;
        out.waiting_today += today && it.state == 0;
        out.later += it.state == 0 && it.first > day && (out.last < 0 || it.first <= out.last);
        if (it.state != 0)
            out.begun++;
        else if (it.first < day)
            out.past++;
        else if ((out.first >= 0 && it.first < out.first) || (out.last >= 0 && it.first > out.last))
            out.outside++;
        else if (std::find(days.begin(), days.end(), it.first) != days.end())
            out.same_day++;
        else
            days.push_back(it.first);
    }
    out.left = days.size();
    std::sort(out.dates.begin(), out.dates.end());
    return true;
}

// Which calendars of a season to look through: the vector's two ends, the size of one, and where its owner's key is.
struct CalendarList {
    uint64_t begin = 0, end = 0, size = 0, key_at = 0;
};

// A season's calendars belong to its drivers in Driver Career and to its teams in My Team: ScheduleComponent builds the
// drivers' (ScheduleSeason +0x40, 0xc8 each) or the teams' (+0x60, 0xd8 each) by two flags. Both hold the same activity
// list at the same place, and the owner's key at +0xc0, a team's in the form of EntrantRecord.team_stat_id. Read from
// the code only (KB: ScheduleSeason, 0x14126c120, 0x140c9cab0), not yet seen in a running game.
constexpr uint64_t TEAM_CALENDARS_BEGIN = 0x60, TEAM_CALENDARS_END = 0x68, TEAM_CALENDAR_SIZE = 0xd8, CALENDAR_OWNER = 0xc0;
constexpr size_t MAX_OWNER_CALENDARS = 256;

inline bool list_reads(const CalendarList &l)
{
    return l.begin && l.end > l.begin && l.size && (l.end - l.begin) % l.size == 0 &&
           (l.end - l.begin) / l.size <= MAX_OWNER_CALENDARS;
}

inline CalendarList team_calendars(uint64_t season, Read rd, void *user)
{
    CalendarList l{0, 0, TEAM_CALENDAR_SIZE, CALENDAR_OWNER};
    if (!season || !get(rd, user, season + TEAM_CALENDARS_BEGIN, l.begin) || !get(rd, user, season + TEAM_CALENDARS_END, l.end))
        l.begin = l.end = 0;
    return l;
}

// The calendar of one owner, or with no owner the first one with the most race weekends. least and most are the race
// weekends of every calendar that reads, so a line can say whether it mattered which one was taken. matches is how many
// have the owner's key; more than one leaves open whose the first is, so nothing may be written to it.
struct CalendarPick {
    uint64_t at = 0;
    size_t calendars = 0, read = 0, matches = 0, least = 0, most = 0;
};

inline bool same_owner(uint32_t a, uint32_t b) { return ((a ^ b) & 0xffff00ffu) == 0; }

inline CalendarPick pick_calendar(const CalendarList &l, const uint32_t *owner, uint16_t day, const Layout &L, Read rd,
                                  void *user)
{
    CalendarPick p;
    if (!list_reads(l))
        return p;
    p.calendars = size_t((l.end - l.begin) / l.size);
    for (uint64_t at = l.begin; at < l.end; at += l.size) {
        RaceDates d;
        if (!race_dates(at, day, L, rd, user, d))
            continue;
        bool first = !p.read++;
        uint32_t key = 0;
        bool match = owner && get(rd, user, at + l.key_at, key) && same_owner(key, *owner);
        p.matches += match;
        if (owner ? match && p.matches == 1 : first || d.weekends > p.most)
            p.at = at;
        p.least = first ? d.weekends : std::min(p.least, d.weekends);
        p.most = std::max(p.most, d.weekends);
    }
    return p;
}

// Only a My Team career whose driver calendars don't read is looked up among the teams.
inline bool looks_at_teams(bool my_team, bool no_driver_calendars) { return my_team && no_driver_calendars; }

// The calendars of a career's two human drivers, found by their driver keys. matches is how many calendars that read have
// each key. dates holds both counts when each key has exactly one. agree means every figure is the same on both, the days
// and states of all race weekends included, so it doesn't matter which one is counted; only then may a warning rest on it.
struct HumanCalendars {
    size_t humans = 0;
    size_t matches[2] = {};
    RaceDates dates[2];
    bool found = false, same_days = false, agree = false;
};

inline HumanCalendars human_calendars(const CalendarList &l, const std::vector<uint32_t> &keys, uint16_t day, const Layout &L,
                                      Read rd, void *user)
{
    HumanCalendars h;
    h.humans = keys.size();
    if (keys.size() != 2 || same_owner(keys[0], keys[1]))
        return h;
    h.found = true;
    for (size_t i = 0; i < 2; ++i) {
        CalendarPick p = pick_calendar(l, &keys[i], day, L, rd, user);
        h.matches[i] = p.matches;
        h.found = h.found && p.matches == 1 && race_dates(p.at, day, L, rd, user, h.dates[i]);
    }
    if (!h.found)
        return h;
    h.same_days = std::ranges::equal(h.dates[0].dates, h.dates[1].dates,
                                     [](const RaceDay &a, const RaceDay &b) { return a.first == b.first && a.last == b.last; });
    h.agree = h.dates[0] == h.dates[1];
    return h;
}

inline std::string humans_text(const HumanCalendars &h)
{
    auto n = [](size_t v) { return std::to_string(v); };
    std::string out = "; human drivers: " + n(h.humans);
    if (h.humans != 2)
        return out + ", their calendars are not compared, no warning";
    if (!h.found)
        return out + ", " + n(h.matches[0]) + " and " + n(h.matches[1]) +
               " calendar(s) with their keys, not compared, no warning";
    out += ", " + n(h.dates[0].weekends) + " and " + n(h.dates[1].weekends) + " race weekends, " + n(h.dates[0].left) + " and " +
           n(h.dates[1].left) + " date(s) left, ";
    if (!h.same_days)
        return out + "the days differ, no warning";
    return out + (h.agree ? "same days" : "same days but not the same otherwise, no warning");
}

enum class Source { player, humans, fullest };

// Ends the race dates line when it was not counted from the calendar of a career's one human driver.
inline std::string source_text(const char *owners, const CalendarPick &p, Source source)
{
    auto n = [](size_t v) { return std::to_string(v); };
    const char *whose = source == Source::player   ? "the player's"
                        : source == Source::humans ? "the human drivers'"
                                                   : "the one with the most race weekends";
    return std::string("; source: ") + owners + " calendars, " + whose + " (" +
           (source == Source::player ? n(p.matches) + " with the player's key, " : std::string()) + n(p.read) + " of " +
           n(p.calendars) + " read, " + n(p.least) + " to " + n(p.most) + " race weekends each)";
}

// The rounds still to start: a weekend in progress is not one of them, nor is its date one of the dates left.
inline uint32_t rounds_left(const Weekend &w)
{
    if (!w.round || w.round > w.rounds)
        return 0;
    return w.rounds - w.round + (w.progress == WEEKEND_NOT_STARTED ? 1 : 0);
}

// championship is the season index the championship is in, or -1 when it does not read.
inline std::string race_dates_line(const RaceDates &d, const Weekend &w, uint16_t day, uint32_t season, int championship)
{
    auto n = [](auto v) { return std::to_string(v); };
    std::string s = "[career] race dates: ";
    s += w.rounds ? n(rounds_left(w)) + " round(s) left (round " + n(w.round) + "/" + n(w.rounds) + ", weekend " +
                        progress_name(w.progress) + ")"
                  : "rounds left unknown (the current weekend is not readable)";
    s += ", " + n(d.left) + " race date(s) left from day " + n(day) + "; season days " + (d.first < 0 ? "unknown" : n(d.first)) +
         " to " + (d.last < 0 ? "unknown" : n(d.last)) + "; " + n(d.weekends) +
         " race weekend(s) on the calendar: " + n(d.begun) + " started or done, " + n(d.past) + " missed, " + n(d.outside) +
         " outside the season, " + n(d.same_day) + " on a day already counted; " + n(d.unknown) +
         " unknown item(s); calendar season " + n(season) + ", championship season " +
         (championship < 0 ? "unknown" : n(championship));
    if (championship >= 0 && uint32_t(championship) != season)
        s += " (they differ)";
    return s;
}

inline std::string more_weekends_line(size_t weekends, const Weekend &w, uint32_t season, size_t length, size_t events,
                                      const std::string &data_group, const std::string &owner)
{
    if (!w.rounds || weekends <= w.rounds)
        return {};
    char buf[400];
    snprintf(buf, sizeof buf,
             "[career] calendar mismatch: %zu race weekends on the career calendar, %u championship rounds (season index "
             "%u, round %u, season length %zu, %zu calendar events, data group %s, owner %s)",
             weekends, w.rounds, season, w.round, length, events, data_group.empty() ? "unknown" : data_group.c_str(),
             owner.empty() ? "none" : owner.c_str());
    return buf;
}

// The player's Driver Career contract (game::DriverContract). The record's end season at +0x24 is what the game's
// contract-ends check 0x140d79cd0 compares with the current season; its length in seasons at +0x20 is known only from
// how Career_Build_DriverContract fills the record, so the line names it, and the first season worked out from it, as
// unproven.
inline constexpr size_t CONTRACT_SEASONS = 0x20, CONTRACT_END_SEASON = 0x24;

struct Contract {
    uint32_t team = 0, seasons = 0, end_season = 0;
    uint16_t signed_day = 0;
    uint8_t state = 0, active = 0;
};

inline std::string contract_line(const char *at, const Contract &c, uint32_t current_team, uint32_t season, uint16_t day)
{
    char buf[420];
    snprintf(buf, sizeof buf,
             "[career] contract at %s: team 0x%08x (%s the player's current team 0x%08x), state %u, active %u, signed on "
             "day %u (today %u), end season %u, current season %u, length in seasons (unproven) %u, first season "
             "(unproven, end - length + 1) %lld",
             at, c.team, c.team == current_team ? "is" : "not", current_team, unsigned(c.state), unsigned(c.active),
             unsigned(c.signed_day), unsigned(day), c.end_season, season, c.seasons,
             static_cast<long long>(c.end_season) - static_cast<long long>(c.seasons) + 1);
    return buf;
}

// The link Career_Decide_ContractNegotiation answers with: the scene the game shows next.
inline std::string contract_decision(uint32_t link)
{
    if (link == 0x5e3c3c2d)
        return "own team only";
    if (link == 0xd2985448)
        return "choose a team";
    if (link == 0x7c9b1ec4)
        return "next, without a contracts component";
    char buf[32];
    snprintf(buf, sizeof buf, "link 0x%08x", link);
    return buf;
}

}
