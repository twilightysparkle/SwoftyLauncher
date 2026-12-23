#pragma once

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <iterator>
#include <string>
#include <string_view>
#include <unordered_set>
#include <vector>

namespace runtime::track_list_guard {

constexpr uintptr_t ENTRY = 0x28;
constexpr uintptr_t CALENDAR_BEGIN = 0x2b0;
constexpr uintptr_t CALENDAR_END = 0x2b8;
constexpr uintptr_t SEASON_EVENTS = 0x2c8;
constexpr size_t FALLBACK_LIMIT = 64;
constexpr uint32_t SEASON_MAX = 255;

constexpr uintptr_t SEASONS_BEGIN = 0x410;
constexpr uintptr_t SEASONS_END = 0x418;
constexpr uintptr_t SEASON_INDEX = 0x428;
constexpr size_t SEASON_RECORD = 0x80;
constexpr uintptr_t DRIVER_CALENDARS_BEGIN = 0x40;
constexpr uintptr_t DRIVER_CALENDARS_END = 0x48;
constexpr size_t DRIVER_CALENDAR = 0xc8;
constexpr uintptr_t ACTIVITIES_BEGIN = 0x50;
constexpr uintptr_t ACTIVITIES_END = 0x58;
constexpr size_t ACTIVITY_SLOT = 0x10;
constexpr uintptr_t SLOT_ACTIVITY = 0x8;
constexpr uintptr_t ACTIVITY_DEF = 0x10;
constexpr uintptr_t DEF_TYPE = 0x10;
constexpr uint8_t RACE_WEEKEND = 0x0a;
constexpr size_t MAX_SEASONS = 64;
constexpr size_t MAX_CALENDARS = 256;
constexpr size_t MAX_ACTIVITIES = 4096;

constexpr uintptr_t COMPONENT_CAREER = 0x278;
constexpr uintptr_t CAREER_DATA = 0xf58;
constexpr uintptr_t DATA_EVENT_LIST = 0x138;
constexpr uintptr_t LIST_BEGIN = 0x8;
constexpr uintptr_t LIST_END = 0x10;
constexpr size_t MAX_EVENT_ROWS = 4096;
constexpr uintptr_t ENTRY_ID = 0x8;
constexpr uintptr_t ENTRY_ACTIVITY = 0x10;
constexpr uintptr_t ENTRY_MINUTES = 0x18;
constexpr uintptr_t ENTRY_DATE = 0x20;
constexpr uintptr_t DEF_ID = 0x8;
constexpr uintptr_t DEF_MODES = 0x60;
constexpr uintptr_t DEF_TRACK = 0xb0;
constexpr uintptr_t ACTIVITY_DAY = 0xa;
constexpr uint32_t MINUTES_PER_DAY = 1440;

constexpr uintptr_t ENTITY_CHAMPIONSHIP = 0x1058;
constexpr uintptr_t CHAMPIONSHIP_SEASONS_BEGIN = 0x548;
constexpr uintptr_t CHAMPIONSHIP_SEASONS_END = 0x550;
constexpr uintptr_t CHAMPIONSHIP_SEASON_INDEX = 0x560;
constexpr uintptr_t SEASON_ENTRY = 0x10;
constexpr uintptr_t SEASON_ENTRY_SEASON = 0x8;
constexpr uintptr_t SEASON_WEEKENDS_BEGIN = 0x288;
constexpr uintptr_t SEASON_WEEKENDS_END = 0x290;
constexpr uintptr_t SEASON_CURRENT_WEEKEND = 0x2a0;
constexpr uintptr_t SEASON_COMPLETION = 0x538;
constexpr uintptr_t WEEKEND_STATE = 0x23c;
constexpr uint32_t SEASON_COMPLETED = 2;

constexpr uint8_t TEAM_HQ_EXIT[] = {0x48, 0x89, 0xf1, 0xb2, 0x05, 0x45, 0x31, 0xc0, 0xe8};
constexpr size_t TEAM_HQ_EXIT_SPAN = 0x400;

inline size_t team_hq_exit_back(const uint8_t *before, size_t n)
{
    size_t back = 0;
    for (size_t i = 0; i + sizeof TEAM_HQ_EXIT <= n; ++i) {
        if (!std::equal(TEAM_HQ_EXIT, TEAM_HQ_EXIT + sizeof TEAM_HQ_EXIT, before + i))
            continue;
        if (back)
            return 0;
        back = n - i;
    }
    return back;
}

constexpr const char *SESSION_EXIT_NAMES[] = {
    "eNONE",    "eFRONT_END", "eNEXT_SESSION", "eNEXT_TRACK",      "eFRONT_END_DISCONNECT",
    "eTEAM_HQ", "eSTORY_HUB", "eCONTRACT",     "eCHALLENGE_CAREER"};

inline const char *session_exit_name(uint32_t exit)
{
    return exit < std::size(SESSION_EXIT_NAMES) ? SESSION_EXIT_NAMES[exit] : "unknown";
}

inline bool career_mode(std::string_view mode) { return mode.starts_with("driver_career") || mode.starts_with("my_team"); }

constexpr unsigned EXIT_WATCH_STATES = 12;

struct ExitWatch {
    uint64_t fired_ms = 0;
    unsigned left = 0;

    void fired(uint64_t now)
    {
        fired_ms = now ? now : 1;
        left = EXIT_WATCH_STATES;
    }

    bool entering(std::string_view state)
    {
        if (!left)
            return false;
        left = state == "StateLoadSession" || state == "StateTeamHQ" ? 0 : left - 1;
        return true;
    }
};

inline std::string exit_origin(uint64_t fired_ms, uint64_t now)
{
    if (!fired_ms)
        return "SessionExit set by the game, the missing weekend guard has not fired this run";
    return "SessionExit set to eTEAM_HQ by the missing weekend guard " + std::to_string(now - fired_ms) + " ms ago";
}

struct Load {
    uintptr_t component = 0;
    uint64_t entry = UINT64_MAX;
    int prev_id = -1;
    size_t stored = 0, season = 0, weekends = 0, limit = 0;
    bool blown = false;
    size_t kept = 0, dropped = 0, reused = 0, extra = 0, moved = 0;
    int64_t last_date = 0;
    std::vector<uint16_t> unraced;
    std::unordered_set<uintptr_t> rows;
};

struct Candidate {
    uintptr_t row = 0;
    uint16_t activity = 0;
    int64_t date = 0;
};

inline size_t entries(uintptr_t begin, uintptr_t end) { return end > begin ? (end - begin) / ENTRY : 0; }

inline size_t season_events(uint32_t raw) { return raw >= 1 && raw <= SEASON_MAX ? raw : 0; }

template <class Read> size_t race_weekends(uintptr_t component, Read &&read)
{
    uint64_t sb = 0, se = 0;
    uint32_t index = 0;
    if (!read(component + SEASONS_BEGIN, sb) || !read(component + SEASONS_END, se) || !read(component + SEASON_INDEX, index))
        return 0;
    if (!sb || se <= sb || (se - sb) % SEASON_RECORD || (se - sb) / SEASON_RECORD > MAX_SEASONS ||
        index >= (se - sb) / SEASON_RECORD)
        return 0;
    uintptr_t season = uintptr_t(sb) + index * SEASON_RECORD;
    uint64_t cb = 0, ce = 0;
    if (!read(season + DRIVER_CALENDARS_BEGIN, cb) || !read(season + DRIVER_CALENDARS_END, ce))
        return 0;
    if (!cb || ce <= cb || (ce - cb) % DRIVER_CALENDAR || (ce - cb) / DRIVER_CALENDAR > MAX_CALENDARS)
        return 0;
    size_t best = 0;
    for (uintptr_t calendar = uintptr_t(cb); calendar < ce; calendar += DRIVER_CALENDAR) {
        uint64_t ab = 0, ae = 0;
        if (!read(calendar + ACTIVITIES_BEGIN, ab) || !read(calendar + ACTIVITIES_END, ae))
            continue;
        if (!ab || ae <= ab || (ae - ab) % ACTIVITY_SLOT || (ae - ab) / ACTIVITY_SLOT > MAX_ACTIVITIES)
            continue;
        size_t count = 0;
        for (uintptr_t slot = uintptr_t(ab); slot < ae; slot += ACTIVITY_SLOT) {
            uint64_t activity = 0, def = 0;
            uint8_t type = 0;
            if (read(slot + SLOT_ACTIVITY, activity) && activity && read(uintptr_t(activity) + ACTIVITY_DEF, def) && def &&
                read(uintptr_t(def) + DEF_TYPE, type) && type == RACE_WEEKEND)
                ++count;
        }
        best = std::max(best, count);
    }
    return best <= FALLBACK_LIMIT ? best : 0;
}

inline size_t limit_for(size_t season, size_t weekends = 0)
{
    size_t limit = std::max(season, weekends);
    return limit ? limit : FALLBACK_LIMIT;
}

inline void reset(Load &load, uintptr_t component, size_t stored, size_t season, size_t weekends = 0)
{
    load = Load{};
    load.component = component;
    load.stored = stored;
    load.season = season;
    load.weekends = weekends;
    load.limit = limit_for(season, weekends);
    load.blown = stored > load.limit;
}

inline bool fresh(const Load &load, uintptr_t component, size_t calendar) { return calendar == 0 || component != load.component; }

inline bool enter(Load &load, uint64_t entry, uint8_t id)
{
    if (entry == load.entry)
        return false;
    load.entry = entry;
    bool run = load.prev_id == id;
    load.prev_id = id;
    if (load.blown && (run || load.kept >= load.limit)) {
        ++load.dropped;
        return false;
    }
    return true;
}

inline uintptr_t choose(Load &load, const std::vector<Candidate> &matches)
{
    if (matches.empty())
        return 0;
    const Candidate *first = nullptr, *raced = nullptr, *later = nullptr;
    for (const Candidate &c : matches) {
        if (load.rows.count(c.row))
            continue;
        if (!first)
            first = &c;
        if (!later && c.date >= load.last_date)
            later = &c;
        if (!raced && std::find(load.unraced.begin(), load.unraced.end(), c.activity) != load.unraced.end())
            raced = &c;
    }
    const Candidate *pick = raced ? raced : load.moved && later ? later : first;
    if (!pick) {
        pick = &matches.front();
        ++load.reused;
    } else {
        if (pick != first)
            ++load.moved;
        load.last_date = pick->date;
    }
    auto weekend = std::find(load.unraced.begin(), load.unraced.end(), pick->activity);
    if (weekend != load.unraced.end())
        load.unraced.erase(weekend);
    load.rows.insert(pick->row);
    load.extra += matches.size() - 1;
    ++load.kept;
    return pick->row;
}

inline bool last_entry(uint64_t index, uint64_t stored) { return index + 1 >= stored; }

inline Load finish(Load &load, uintptr_t component)
{
    Load done = load.component == component ? load : Load{};
    load = Load{};
    return done;
}

inline std::string load_line(uintptr_t component, size_t stored, size_t loaded, const Load *guard)
{
    char buf[400];
    snprintf(buf, sizeof buf,
             "[saves] custom_track_list loaded (schedule component 0x%llx): %zu stored entr%s -> %zu calendar event%s",
             (unsigned long long)component, stored, stored == 1 ? "y" : "ies", loaded, loaded == 1 ? "" : "s");
    std::string s = buf;
    if (!guard)
        return s;
    if (guard->season && guard->weekends)
        snprintf(buf, sizeof buf, " (season event list %zu, %zu race weekend%s on the career calendar)", guard->season,
                 guard->weekends, guard->weekends == 1 ? "" : "s");
    else if (guard->season)
        snprintf(buf, sizeof buf, " (season event list %zu)", guard->season);
    else if (guard->weekends)
        snprintf(buf, sizeof buf, " (season event list unknown, %zu race weekend%s on the career calendar)", guard->weekends,
                 guard->weekends == 1 ? "" : "s");
    else
        snprintf(buf, sizeof buf, " (season event list unknown, limit %zu)", guard->limit);
    s += buf;
    if (!guard->blown && guard->season && guard->stored > guard->season) {
        snprintf(buf, sizeof buf, "; more entries than the season event list, all kept: the career calendar races %zu weekend%s",
                 guard->weekends, guard->weekends == 1 ? "" : "s");
        s += buf;
    }
    if (guard->extra) {
        snprintf(buf, sizeof buf, "; %zu more matching event%s the game would also have loaded skipped", guard->extra,
                 guard->extra == 1 ? "" : "s");
        s += buf;
    }
    if (guard->moved) {
        snprintf(buf, sizeof buf, "; %zu entr%s took a later event with the same id to match the career calendar", guard->moved,
                 guard->moved == 1 ? "y" : "ies");
        s += buf;
    }
    if (guard->reused) {
        snprintf(buf, sizeof buf, "; %zu entr%s repeat an event already in the calendar", guard->reused,
                 guard->reused == 1 ? "y" : "ies");
        s += buf;
    }
    if (guard->blown) {
        snprintf(buf, sizeof buf,
                 "; blown up (more than %zu entries): a run of one id reads as one entry, %zu stored entr%s dropped",
                 guard->limit, guard->dropped, guard->dropped == 1 ? "y" : "ies");
        s += buf;
    }
    if (!guard->extra && !guard->reused && !guard->blown)
        s += ", no repeats";
    return s;
}

inline std::string save_line(uintptr_t component, size_t count)
{
    char buf[200];
    snprintf(buf, sizeof buf, "[saves] custom_track_list saved (schedule component 0x%llx): %zu calendar event%s",
             (unsigned long long)component, count, count == 1 ? "" : "s");
    return buf;
}

struct SaveLog {
    uintptr_t component[8] = {};
    size_t count[8] = {};
    size_t next = 0;

    bool changed(uintptr_t comp, size_t n)
    {
        for (size_t i = 0; i < 8; i++)
            if (component[i] == comp) {
                if (count[i] == n)
                    return false;
                count[i] = n;
                return true;
            }
        component[next] = comp;
        count[next] = n;
        next = (next + 1) % 8;
        return true;
    }
};

struct Weekend {
    uint16_t id = 0;
    uint16_t day = 0;
    bool used = false;
};

template <class Read> std::vector<Weekend> calendar_weekends(uintptr_t component, Read &&read)
{
    std::vector<Weekend> best;
    uint64_t sb = 0, se = 0;
    uint32_t index = 0;
    if (!read(component + SEASONS_BEGIN, sb) || !read(component + SEASONS_END, se) || !read(component + SEASON_INDEX, index))
        return best;
    if (!sb || se <= sb || (se - sb) % SEASON_RECORD || (se - sb) / SEASON_RECORD > MAX_SEASONS ||
        index >= (se - sb) / SEASON_RECORD)
        return best;
    uintptr_t season = uintptr_t(sb) + index * SEASON_RECORD;
    uint64_t cb = 0, ce = 0;
    if (!read(season + DRIVER_CALENDARS_BEGIN, cb) || !read(season + DRIVER_CALENDARS_END, ce))
        return best;
    if (!cb || ce <= cb || (ce - cb) % DRIVER_CALENDAR || (ce - cb) / DRIVER_CALENDAR > MAX_CALENDARS)
        return best;
    for (uintptr_t calendar = uintptr_t(cb); calendar < ce; calendar += DRIVER_CALENDAR) {
        uint64_t ab = 0, ae = 0;
        if (!read(calendar + ACTIVITIES_BEGIN, ab) || !read(calendar + ACTIVITIES_END, ae))
            continue;
        if (!ab || ae <= ab || (ae - ab) % ACTIVITY_SLOT || (ae - ab) / ACTIVITY_SLOT > MAX_ACTIVITIES)
            continue;
        std::vector<Weekend> found;
        for (uintptr_t slot = uintptr_t(ab); slot < ae; slot += ACTIVITY_SLOT) {
            uint64_t activity = 0, def = 0;
            uint8_t type = 0;
            Weekend w;
            if (read(slot + SLOT_ACTIVITY, activity) && activity && read(uintptr_t(activity) + ACTIVITY_DEF, def) && def &&
                read(uintptr_t(def) + DEF_TYPE, type) && type == RACE_WEEKEND && read(uintptr_t(def) + DEF_ID, w.id) &&
                read(uintptr_t(activity) + ACTIVITY_DAY, w.day))
                found.push_back(w);
        }
        if (found.size() > best.size())
            best.swap(found);
    }
    return best;
}

inline std::string date_text(int64_t seconds)
{
    if (seconds <= 0 || seconds >= 7258118400)
        return std::to_string(seconds);
    int64_t z = seconds / 86400 + 719468;
    int64_t era = z / 146097;
    int64_t doe = z - era * 146097;
    int64_t yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    int64_t doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    int64_t mp = (5 * doy + 2) / 153;
    int day = int(doy - (153 * mp + 2) / 5 + 1);
    int month = int(mp < 10 ? mp + 3 : mp - 9);
    int year = int(yoe + era * 400 + (month <= 2));
    char buf[48];
    snprintf(buf, sizeof buf, "%04d-%02d-%02d", year, month, day);
    return buf;
}

struct Event {
    uint8_t id = 0;
    uint64_t def = 0;
    uint32_t minutes = 0;
    int64_t date = 0;
};

template <class Read> bool read_event(uintptr_t at, Event &e, Read &&read)
{
    return read(at + ENTRY_ID, e.id) && read(at + ENTRY_ACTIVITY, e.def) && read(at + ENTRY_MINUTES, e.minutes) &&
           read(at + ENTRY_DATE, e.date);
}

template <class Read> std::vector<std::string> mismatch_lines(uintptr_t component, Read &&read)
{
    std::vector<std::string> lines;
    std::vector<Weekend> weekends = calendar_weekends(component, read);
    uint64_t cb = 0, ce = 0;
    if (!read(component + CALENDAR_BEGIN, cb) || !read(component + CALENDAR_END, ce))
        return lines;
    size_t count = entries(uintptr_t(cb), uintptr_t(ce));
    if (weekends.empty() || count <= weekends.size() || count > SEASON_MAX)
        return lines;

    std::vector<Event> rows;
    uint64_t career = 0, data = 0, list = 0, rb = 0, re = 0;
    if (read(component + COMPONENT_CAREER, career) && career && read(uintptr_t(career) + CAREER_DATA, data) && data &&
        read(uintptr_t(data) + DATA_EVENT_LIST, list) && list && read(uintptr_t(list) + LIST_BEGIN, rb) &&
        read(uintptr_t(list) + LIST_END, re) && entries(uintptr_t(rb), uintptr_t(re)) <= MAX_EVENT_ROWS) {
        for (uintptr_t row = uintptr_t(rb); row < re; row += ENTRY) {
            Event e;
            read_event(row, e, read);
            rows.push_back(e);
        }
    }

    std::vector<Event> calendar(count);
    std::vector<uint16_t> ids(count, 0);
    std::vector<int> taken(count, -1);
    for (size_t i = 0; i < count; i++) {
        read_event(uintptr_t(cb) + i * ENTRY, calendar[i], read);
        if (calendar[i].def)
            read(uintptr_t(calendar[i].def) + DEF_ID, ids[i]);
    }
    for (int pass = 0; pass < 2; pass++)
        for (size_t i = 0; i < count; i++)
            for (size_t w = 0; w < weekends.size() && taken[i] < 0; w++)
                if (!weekends[w].used && calendar[i].def && weekends[w].id == ids[i] &&
                    (pass == 1 || weekends[w].day == calendar[i].minutes / MINUTES_PER_DAY)) {
                    weekends[w].used = true;
                    taken[i] = int(w);
                }

    char buf[400];
    snprintf(buf, sizeof buf,
             "[saves] career calendar mismatch (schedule component 0x%llx): %zu events, %zu race weekends on the career "
             "calendar, %zu rows in the event list",
             (unsigned long long)component, count, weekends.size(), rows.size());
    lines.push_back(buf);
    for (size_t i = 0; i < count; i++) {
        const Event &e = calendar[i];
        size_t matched = 0;
        long chosen = -1;
        for (size_t r = 0; r < rows.size(); r++) {
            if (rows[r].id != e.id)
                continue;
            ++matched;
            if (chosen < 0 && rows[r].def == e.def && rows[r].date == e.date)
                chosen = long(r);
        }
        uint8_t type = 0, track = 0;
        uint32_t modes = 0;
        if (e.def) {
            read(uintptr_t(e.def) + DEF_TYPE, type);
            read(uintptr_t(e.def) + DEF_TRACK, track);
            read(uintptr_t(e.def) + DEF_MODES, modes);
        }
        std::string weekend = "no race weekend";
        if (taken[i] >= 0)
            weekend = "race weekend on day " + std::to_string(weekends[taken[i]].day);
        snprintf(buf, sizeof buf,
                 "[saves] calendar event %zu of %zu: stat id %u, row %ld of %zu matching, date %s, day %u, activity %u "
                 "(type %u, modes 0x%x, track %u): %s",
                 i + 1, count, unsigned(e.id), chosen, matched, date_text(e.date).c_str(), unsigned(e.minutes / MINUTES_PER_DAY),
                 unsigned(ids[i]), unsigned(type), unsigned(modes), unsigned(track), weekend.c_str());
        lines.push_back(buf);
    }
    for (const Weekend &w : weekends)
        if (!w.used) {
            snprintf(buf, sizeof buf, "[saves] calendar race weekend without an event: activity %u on day %u", unsigned(w.id),
                     unsigned(w.day));
            lines.push_back(buf);
        }
    return lines;
}

struct CompletionLog {
    uint64_t season = 0;
    uint32_t current = 0;

    template <class Read> std::string line(uintptr_t entity, Read &&read)
    {
        uint64_t champ = 0, sb = 0, se = 0, found = 0, wb = 0, we = 0, weekend = 0;
        uint32_t index = 0, now = 0, completion = 0, state = 0;
        if (!read(entity + ENTITY_CHAMPIONSHIP, champ) || !champ || !read(uintptr_t(champ) + CHAMPIONSHIP_SEASONS_BEGIN, sb) ||
            !read(uintptr_t(champ) + CHAMPIONSHIP_SEASONS_END, se) ||
            !read(uintptr_t(champ) + CHAMPIONSHIP_SEASON_INDEX, index) || !sb || se <= sb || index >= (se - sb) / SEASON_ENTRY ||
            !read(uintptr_t(sb + index * SEASON_ENTRY + SEASON_ENTRY_SEASON), found) || !found ||
            !read(uintptr_t(found) + SEASON_COMPLETION, completion) || completion == SEASON_COMPLETED ||
            !read(uintptr_t(found) + SEASON_CURRENT_WEEKEND, now) || (found == season && now == current))
            return {};
        read(uintptr_t(found) + SEASON_WEEKENDS_BEGIN, wb);
        read(uintptr_t(found) + SEASON_WEEKENDS_END, we);
        size_t weekends = wb && we > wb ? size_t(we - wb) / sizeof(uint64_t) : 0;
        bool have = now < weekends && read(uintptr_t(wb + now * sizeof(uint64_t)), weekend) && weekend &&
                    read(uintptr_t(weekend) + WEEKEND_STATE, state);
        if (have && (now + 1 < weekends || state != SEASON_COMPLETED))
            return {};
        season = found;
        current = now;
        char buf[240];
        snprintf(buf, sizeof buf,
                 "[saves] career season completion: season index %u, round %u, %zu weekends, current weekend index %u "
                 "(weekend state %d, season completion %u)",
                 index, now + 1, weekends, now, have ? int(state) : -1, completion);
        return buf;
    }
};

}
