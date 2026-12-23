// Host-native unit test for the core's career calendar track list guard (native/src/core/guards/tracks/track_list_guard_logic.hpp):
// the game's custom_track_list load loop is replayed with and without the guard over event rows that share ids, a
// track twice in one season, duplicate event rows, clean saves over several save and load cycles, a save the game
// already blew up, a season longer than the default event list, and the race weekends read from the career calendar.
// Built and run by native/test/run_tests.sh track_list_guard.

#include "core/guards/env.hpp"
#include "core/guards/tracks/track_list_guard_logic.hpp"

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace tl = runtime::track_list_guard;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static uintptr_t addr(size_t row) { return 0x10000 + row * tl::ENTRY; }

static std::vector<size_t> load(const std::vector<uint8_t> &rows, const std::vector<uint8_t> &stored, tl::Load *guard,
                                size_t season, tl::Load *done = nullptr, uintptr_t component = 1, size_t weekends = 0)
{
    std::vector<size_t> calendar;
    std::vector<tl::Candidate> matches;
    for (size_t e = 0; e < stored.size(); e++) {
        for (size_t r = 0; r < rows.size(); r++) {
            if (rows[r] != stored[e])
                continue;
            if (!guard) {
                calendar.push_back(r);
                continue;
            }
            if (tl::fresh(*guard, component, calendar.size()))
                tl::reset(*guard, component, stored.size(), season, weekends);
            if (!tl::enter(*guard, e, stored[e]))
                continue;
            matches.clear();
            for (size_t m = r; m < rows.size(); m++)
                if (rows[m] == stored[e])
                    matches.push_back({addr(m)});
            r = (tl::choose(*guard, matches) - 0x10000) / tl::ENTRY;
            calendar.push_back(r);
        }
        if (guard && tl::last_entry(e, stored.size())) {
            tl::Load d = tl::finish(*guard, component);
            if (done)
                *done = d;
        }
    }
    return calendar;
}

static std::vector<uint8_t> save(const std::vector<uint8_t> &rows, const std::vector<size_t> &calendar)
{
    std::vector<uint8_t> out;
    for (size_t r : calendar)
        out.push_back(rows[r]);
    return out;
}

static std::vector<uint8_t> memory(0x40000);

template <class T> static void put(uintptr_t at, T value) { std::memcpy(memory.data() + at, &value, sizeof value); }

static bool peek(uintptr_t at, uint8_t *out, size_t size)
{
    if (!at || at + size > memory.size())
        return false;
    std::memcpy(out, memory.data() + at, size);
    return true;
}

static auto reader = [](uintptr_t at, auto &out) { return peek(at, reinterpret_cast<uint8_t *>(&out), sizeof out); };

static void mismatch_case()
{
    constexpr uintptr_t comp = 0x1000, record = 0x2000, calendar = 0x3000, slots = 0x4000, events = 0x5000, rows = 0x6000,
                        defs = 0x8000, activities = 0x9000, career = 0xa000, data = 0xc000, list = 0xd000;
    std::fill(memory.begin(), memory.end(), 0);
    put<uint64_t>(comp + tl::SEASONS_BEGIN, record);
    put<uint64_t>(comp + tl::SEASONS_END, record + tl::SEASON_RECORD);
    put<uint64_t>(record + tl::DRIVER_CALENDARS_BEGIN, calendar);
    put<uint64_t>(record + tl::DRIVER_CALENDARS_END, calendar + tl::DRIVER_CALENDAR);
    put<uint64_t>(calendar + tl::ACTIVITIES_BEGIN, slots);
    put<uint64_t>(calendar + tl::ACTIVITIES_END, slots + 2 * tl::ACTIVITY_SLOT);
    put<uint64_t>(comp + tl::CALENDAR_BEGIN, events);
    put<uint64_t>(comp + tl::CALENDAR_END, events + 3 * tl::ENTRY);
    put<uint64_t>(comp + tl::COMPONENT_CAREER, career);
    put<uint64_t>(career + tl::CAREER_DATA, data);
    put<uint64_t>(data + tl::DATA_EVENT_LIST, list);
    put<uint64_t>(list + tl::LIST_BEGIN, rows);
    put<uint64_t>(list + tl::LIST_END, rows + 4 * tl::ENTRY);
    for (size_t i = 0; i < 3; i++) {
        uintptr_t def = defs + i * 0x100;
        put<uint16_t>(def + tl::DEF_ID, uint16_t(800 + i));
        put<uint8_t>(def + tl::DEF_TYPE, tl::RACE_WEEKEND);
        put<uint8_t>(def + tl::DEF_TRACK, uint8_t(14 + i));
        put<uint32_t>(def + tl::DEF_MODES, i == 2 ? 0 : 3);
        for (uintptr_t at : {events + i * tl::ENTRY, rows + (i + 1) * tl::ENTRY}) {
            put<uint8_t>(at + tl::ENTRY_ID, uint8_t(150 + i));
            put<uint64_t>(at + tl::ENTRY_ACTIVITY, def);
            put<uint32_t>(at + tl::ENTRY_MINUTES, uint32_t((100 + 7 * i) * tl::MINUTES_PER_DAY));
            put<int64_t>(at + tl::ENTRY_DATE, 1795651200 + int64_t(i) * 86400);
        }
    }
    put<uint8_t>(rows + tl::ENTRY_ID, 150);
    for (size_t i = 0; i < 2; i++) {
        uintptr_t activity = activities + i * 0x20;
        put<uint64_t>(slots + i * tl::ACTIVITY_SLOT + tl::SLOT_ACTIVITY, activity);
        put<uint64_t>(activity + tl::ACTIVITY_DEF, defs + i * 0x100);
        put<uint16_t>(activity + tl::ACTIVITY_DAY, uint16_t(100 + 7 * i));
    }
    std::vector<std::string> lines = tl::mismatch_lines(comp, reader);
    expect(lines.size() == 4, "a calendar with more events than race weekends logs a header and one line per event");
    expect(lines.size() == 4 && lines[1].find("stat id 150, row 1 of 2 matching, date 2026-11-26, day 100, activity 800 "
                                              "(type 10, modes 0x3, track 14): race weekend on day 100") != std::string::npos,
           "an event line names its row, date, activity and race weekend");
    expect(lines.size() == 4 && lines[3].find("(type 10, modes 0x0, track 16): no race weekend") != std::string::npos,
           "the event without a race weekend says so");
    put<uint64_t>(comp + tl::CALENDAR_END, events + 2 * tl::ENTRY);
    expect(tl::mismatch_lines(comp, reader).empty(), "a calendar with a race weekend per event logs nothing");
}

static void completion_case()
{
    constexpr uintptr_t entity = 0x10000, champ = 0x12000, seasons = 0x13000, season = 0x14000, weekends = 0x15000,
                        weekend = 0x16000;
    std::fill(memory.begin(), memory.end(), 0);
    put<uint64_t>(entity + tl::ENTITY_CHAMPIONSHIP, champ);
    put<uint64_t>(champ + tl::CHAMPIONSHIP_SEASONS_BEGIN, seasons);
    put<uint64_t>(champ + tl::CHAMPIONSHIP_SEASONS_END, seasons + tl::SEASON_ENTRY);
    put<uint64_t>(seasons + tl::SEASON_ENTRY_SEASON, season);
    put<uint64_t>(season + tl::SEASON_WEEKENDS_BEGIN, weekends);
    put<uint64_t>(season + tl::SEASON_WEEKENDS_END, weekends + 19 * 8);
    put<uint32_t>(season + tl::SEASON_CURRENT_WEEKEND, 16);
    put<uint64_t>(weekends + 16 * 8, weekend);
    put<uint32_t>(weekend + tl::WEEKEND_STATE, 2);
    tl::CompletionLog log;
    expect(log.line(entity, reader).empty(), "a season with weekends left logs no completion line");
    put<uint64_t>(season + tl::SEASON_WEEKENDS_END, weekends + 17 * 8);
    expect(log.line(entity, reader) == "[saves] career season completion: season index 0, round 17, 17 weekends, current "
                                       "weekend index 16 (weekend state 2, season completion 0)",
           "the season completion line names the season, round and weekends");
    expect(log.line(entity, reader).empty(), "the season completion line is logged once");
    put<uint32_t>(season + tl::SEASON_CURRENT_WEEKEND, 19);
    expect(log.line(entity, reader).find("index 19 (weekend state -1") != std::string::npos,
           "a current weekend past the end has no state");
}

struct Dated {
    uint16_t activity;
    int date;
};

static const Dated SHARED_IDS_2017[20][3] = {
    {{846, 321}, {6, 326}, {835, 1022}},   {{829, 409}, {14, 409}, {838, 1029}},  {{12, 416}, {818, 512}, {830, 1105}},
    {{97, 430}, {817, 519}, {845, 1112}},  {{2, 519}, {819, 528}, {832, 1126}},   {{816, 319}, {8, 528}, {820, 604}},
    {{843, 326}, {9, 611}, {833, 618}},    {{814, 409}, {1, 625}, {822, 627}},    {{828, 416}, {831, 704}, {0, 709}},
    {{829, 423}, {15, 716}, {824, 716}},   {{844, 507}, {825, 723}, {4, 730}},    {{840, 514}, {19, 827}, {826, 827}},
    {{819, 528}, {10, 903}, {827, 910}},   {{820, 618}, {17, 917}, {828, 924}},   {{817, 625}, {99, 1001}, {829, 1003}},
    {{836, 702}, {20, 1008}, {834, 1024}}, {{822, 709}, {22, 1022}, {832, 1031}}, {{824, 730}, {7, 1029}, {830, 1105}},
    {{814, 312}, {825, 827}, {5, 1112}},   {{846, 321}, {842, 903}, {24, 1126}},
};

static std::vector<uint16_t> load_2017(std::vector<uint16_t> weekends, tl::Load &guard)
{
    tl::reset(guard, 1, 20, 24, weekends.size());
    guard.unraced = weekends;
    std::vector<uint16_t> picked;
    for (size_t e = 0; e < 20; e++) {
        std::vector<tl::Candidate> matches;
        for (size_t m = 0; m < 3; m++)
            matches.push_back({addr(e * 3 + m), SHARED_IDS_2017[e][m].activity, SHARED_IDS_2017[e][m].date});
        size_t row = (tl::choose(guard, matches) - 0x10000) / tl::ENTRY;
        picked.push_back(SHARED_IDS_2017[e][row - e * 3].activity);
    }
    return picked;
}

static void stat_ids_shared_past_a_byte()
{
    const std::vector<uint16_t> round_tracks = {6, 14, 12, 97, 2, 8, 9, 1, 0, 15, 4, 19, 10, 17, 99, 20, 22, 7, 5, 24};
    const std::vector<uint16_t> weekends = {6, 14, 12, 2, 8, 9, 1, 0, 15, 4, 19, 10, 17, 20, 22, 7, 5, 24};
    tl::Load guard;
    expect(load_2017(weekends, guard) == round_tracks,
           "ids 54..73 shared with rows 256 and 512 above load the 2017 rounds the career calendar races");
    expect(guard.moved == 17 && tl::load_line(1, 20, 20, &guard).find("17 entries took a later event") != std::string::npos,
           "the load line counts the entries that passed over an earlier row");
    const std::vector<uint16_t> earliest = {846, 829, 12,  97,  2,   816, 843, 814, 828, 829,
                                            844, 840, 819, 820, 817, 836, 822, 824, 814, 846};
    expect(load_2017({}, guard) == earliest && !guard.moved, "without race weekends to read each entry takes its first row");
}

static void team_hq_exit_is_found_once()
{
    std::vector<uint8_t> code(tl::TEAM_HQ_EXIT_SPAN, 0x90);
    expect(tl::team_hq_exit_back(code.data(), code.size()) == 0, "no Team HQ branch before the weekend read");
    std::copy(std::begin(tl::TEAM_HQ_EXIT), std::end(tl::TEAM_HQ_EXIT), code.begin() + 0x100);
    expect(tl::team_hq_exit_back(code.data(), code.size()) == code.size() - 0x100, "the branch's distance from the read");
    std::copy(std::begin(tl::TEAM_HQ_EXIT), std::end(tl::TEAM_HQ_EXIT), code.begin() + 0x200);
    expect(tl::team_hq_exit_back(code.data(), code.size()) == 0, "two matches are not trusted");
}

static std::vector<std::string> watched(tl::ExitWatch &watch, const std::vector<const char *> &states)
{
    std::vector<std::string> out;
    for (const char *state : states)
        if (watch.entering(state))
            out.push_back(state);
    return out;
}

static void a_season_change_without_the_guard_logs_nothing()
{
    tl::ExitWatch watch;
    expect(watched(watch, {"StateTeamHQUpdate", "StateTeamHQToSession", "#ee00d615", "#1ee88f53", "#05f014a4", "#0909c0c4",
                           "#573a66a7", "StateTeamHQ", "StateTeamHQUpdate", "StateTeamHQTimeAdvance", "StateLoadSession"})
               .empty(),
           "10515 and 10546: the guard never fired, so no next state is logged");
    expect(tl::exit_origin(watch.fired_ms, 5000) ==
               "SessionExit set by the game, the missing weekend guard has not fired this run",
           "no guard exit");
}

static void the_states_after_the_guard_end_at_the_load()
{
    tl::ExitWatch watch;
    watch.fired(1000);
    expect(watched(watch, {"#d7a3c16e", "StateLoadSession", "StateSession"}) ==
               std::vector<std::string>{"#d7a3c16e", "StateLoadSession"},
           "10622: the states up to the load that followed the guard");
    expect(tl::exit_origin(watch.fired_ms, 2330) == "SessionExit set to eTEAM_HQ by the missing weekend guard 1330 ms ago",
           "the guard's exit and its age");
    watch.fired(3000);
    expect(watched(watch, {"StateTeamHQ", "StateLoadSession"}) == std::vector<std::string>{"StateTeamHQ"},
           "a return to Team HQ ends the watch");
    watch.fired(4000);
    std::vector<const char *> many(20, "#00000001");
    expect(watched(watch, many).size() == tl::EXIT_WATCH_STATES, "the watch is bounded");
}

static void session_exits_and_career_modes()
{
    expect(std::string(tl::session_exit_name(5)) == "eTEAM_HQ", "the exit the guard takes");
    expect(std::string(tl::session_exit_name(9)) == "unknown", "past the table");
    expect(tl::career_mode("driver_career_sw_progressive") && tl::career_mode("my_team"), "career modes");
    expect(!tl::career_mode("grand_prix") && !tl::career_mode("time_trial") && !tl::career_mode("unknown"),
           "other modes are not judged");
}

int main()
{
    a_season_change_without_the_guard_logs_nothing();
    the_states_after_the_guard_end_at_the_load();
    session_exits_and_career_modes();
    team_hq_exit_is_found_once();
    mismatch_case();
    completion_case();
    stat_ids_shared_past_a_byte();
    std::vector<uint8_t> stock;
    for (uint8_t id = 0; id < 24; id++)
        stock.push_back(id);
    const std::vector<uint8_t> season24(stock);
    tl::Load guard;

    {
        std::vector<uint8_t> ids = season24;
        bool flat = true;
        for (int cycle = 0; cycle < 5; cycle++) {
            auto cal = load(stock, ids, &guard, 24);
            flat = flat && cal.size() == 24 && cal == load(stock, ids, nullptr, 24);
            ids = save(stock, cal);
        }
        expect(flat && ids == season24, "a clean 24-event save loads 24 events, as the game does, over 5 save and load cycles");
    }

    {
        std::vector<uint8_t> ids = {0, 5, 5, 9};
        auto game = load(stock, ids, nullptr, 4);
        tl::Load done;
        auto cal = load(stock, ids, &guard, 4, &done);
        expect(game.size() == 4 && cal == game,
               "a track twice in one season with one event row: 2 stored entries load 2 events, as the game does");
        expect(done.reused == 1 && !done.blown, "the second entry is logged as repeating an event already in the calendar");
        bool flat = true;
        for (int cycle = 0; cycle < 5; cycle++) {
            cal = load(stock, ids, &guard, 4);
            flat = flat && cal.size() == 4;
            ids = save(stock, cal);
        }
        expect(flat, "the double header keeps both races over 5 save and load cycles");
    }

    {
        std::vector<uint8_t> rows = stock;
        rows.insert(rows.end(), {0, 0, 0});
        auto game = load(rows, {0}, nullptr, 1);
        tl::Load done;
        auto cal = load(rows, {0}, &guard, 1, &done);
        expect(game.size() == 4, "3 duplicate rows of one id: the game alone loads 4 events for 1 stored entry");
        expect(cal.size() == 1 && cal[0] == 0, "3 duplicate rows of one id: 1 stored entry loads 1 event, the first row");
        expect(done.extra == 3, "the other matching rows are logged as skipped");
        std::vector<uint8_t> ids = save(rows, cal);
        for (int cycle = 0; cycle < 5; cycle++)
            ids = save(rows, load(rows, ids, &guard, 1));
        expect(ids.size() == 1, "3 duplicate rows of one id: no growth over 5 save and load cycles");
        auto twice = load(rows, {0, 0}, &guard, 2);
        expect(twice.size() == 2 && twice[0] != twice[1], "2 stored entries of an id with several rows load 2 different rows");
    }

    std::vector<uint8_t> seasons;
    for (int season = 0; season < 10; season++)
        seasons.insert(seasons.end(), stock.begin(), stock.end());

    {
        std::vector<uint8_t> ids = season24;
        for (int cycle = 0; cycle < 3; cycle++)
            ids = save(seasons, load(seasons, ids, nullptr, 24));
        expect(ids.size() == 24 * 1000,
               "10 seasons sharing ids: the game alone multiplies the calendar 10x per cycle (24 -> 24,000)");
        std::vector<uint8_t> blown;
        for (size_t i = 0; i < 24000; i++)
            blown.push_back(ids[i]);
        for (size_t i = 24000; i < 65535; i++)
            blown.push_back(23);
        tl::Load done;
        auto healed = load(seasons, blown, &guard, 24, &done);
        expect(healed.size() == 24 && save(seasons, healed) == season24,
               "a blown-up 65,535-entry save loads back to the season's 24 events, in order");
        expect(done.blown && done.limit == 24 && done.dropped == 65535 - 24,
               "the load is logged as blown up, with the entries dropped");
        expect(load(seasons, save(seasons, healed), &guard, 24) == healed, "the healed calendar saves and loads unchanged");
        auto grown = save(seasons, load(seasons, season24, nullptr, 24));
        expect(save(seasons, load(seasons, grown, &guard, 24)) == season24,
               "a save the game grew once (240 entries) heals to the 24 stored ids in order");
        auto no_season = load(seasons, blown, &guard, 0, &done);
        expect(no_season.size() == 24 && done.limit == tl::FALLBACK_LIMIT,
               "without a season event list length the bound is 64 and runs of one id still heal to 24 events");
        std::vector<uint8_t> scattered;
        for (size_t i = 0; i < 1000; i++)
            scattered.push_back(uint8_t(i % 24));
        expect(load(seasons, scattered, &guard, 24).size() == 24,
               "a blown-up list that is not in runs is cut at the season's length");
    }

    {
        std::vector<uint8_t> rows = stock;
        rows.insert(rows.end(), stock.begin(), stock.end());
        std::vector<uint8_t> merged;
        for (uint8_t id = 0; id < 24; id++) {
            merged.push_back(id);
            if (id % 3 == 0)
                merged.push_back(id);
        }
        tl::Load done;
        auto cal = load(rows, merged, &guard, 24, &done, 1, 32);
        expect(merged.size() == 32 && cal.size() == 32 && save(rows, cal) == merged,
               "a 32-round season (8 tracks twice) on a 24-event default list loads all 32 rounds in order when the career "
               "calendar races 32 weekends");
        expect(!done.blown && done.dropped == 0 && done.limit == 32, "the 32-round season is not read as blown up");
        bool flat = true;
        std::vector<uint8_t> ids = merged;
        for (int cycle = 0; cycle < 5; cycle++) {
            cal = load(rows, ids, &guard, 24, nullptr, 1, 32);
            flat = flat && cal.size() == 32;
            ids = save(rows, cal);
        }
        expect(flat && ids == merged, "the 32-round season keeps its 32 rounds over 5 save and load cycles");
        std::string line = tl::load_line(1, 32, 32, &done);
        expect(line.find("(season event list 24, 32 race weekends on the career calendar)") != std::string::npos &&
                   line.find("more entries than the season event list, all kept: the career calendar races 32 weekends") !=
                       std::string::npos &&
                   line.find("blown up") == std::string::npos,
               "the load line names the race weekends and says the longer list was kept");
        std::vector<uint8_t> scattered;
        for (uint8_t id = 0; id < 24; id++)
            scattered.push_back(id);
        for (uint8_t id = 0; id < 8; id++)
            scattered.push_back(uint8_t(id * 3));
        expect(load(rows, scattered, &guard, 24, nullptr, 1, 32).size() == 32,
               "a 32-round season whose repeated tracks are not side by side also keeps all 32 rounds");
        expect(load(rows, merged, &guard, 24, nullptr, 1, 0).size() == 24 &&
                   load(rows, merged, &guard, 24, nullptr, 1, 24).size() == 24,
               "without race weekends past 24 the same list is still bounded by the default event list");
        expect(load(rows, merged, &guard, 0, nullptr, 1, 32).size() == 32,
               "the race weekends bound the load when the event list length is not set");
    }

    {
        std::vector<uint8_t> rows = stock;
        rows.insert(rows.end(), stock.begin(), stock.end());
        std::vector<uint8_t> season22(stock.begin(), stock.begin() + 22);
        auto doubled = save(rows, load(rows, season22, nullptr, 24));
        expect(doubled.size() == 44, "two event rows per id: the game alone doubles a 22-round season to 44 entries in one load");
        tl::Load done;
        auto healed = load(rows, doubled, &guard, 24, &done, 1, 22);
        expect(healed.size() == 22 && save(rows, healed) == season22 && done.blown && done.dropped == 22,
               "the 44 = 22x2 doubled list loads back to its 22 rounds in order when the career calendar races 22 weekends");
        healed = load(rows, doubled, &guard, 24, &done, 1, 0);
        expect(healed.size() == 22 && save(rows, healed) == season22,
               "the doubled list also heals to 22 when the race weekends are unreadable");
        auto kept = load(rows, doubled, &guard, 24, &done, 1, 44);
        expect(
            kept.size() == 44 && !done.blown,
            "a career that already races the 44 weekends keeps all 44: a shorter calendar would strand the season's last rounds");
        auto blown = doubled;
        for (int cycle = 0; cycle < 3; cycle++)
            blown = save(rows, load(rows, blown, nullptr, 24));
        expect(blown.size() == 352 && load(rows, blown, &guard, 24, nullptr, 1, 22).size() == 22,
               "a list the game kept doubling (352 entries) heals to the season's 22 rounds");
    }

    {
        std::vector<uint8_t> mem(0x40000);
        const uintptr_t base = 0x100000;
        auto at = [&](uintptr_t a) { return mem.data() + (a - base); };
        auto put = [&](uintptr_t a, auto v) { std::memcpy(at(a), &v, sizeof v); };
        auto read = [&](uintptr_t a, auto &out) {
            if (a < base || a + sizeof out > base + mem.size())
                return false;
            std::memcpy(&out, at(a), sizeof out);
            return true;
        };
        const uintptr_t component = base, seasons = base + 0x1000, calendars = base + 0x2000, slots = base + 0x8000;
        const uintptr_t acts = base + 0x20000, race_def = base + 0x3f000, other_def = base + 0x3f100;
        put(race_def + tl::DEF_TYPE, uint8_t(tl::RACE_WEEKEND));
        put(other_def + tl::DEF_TYPE, uint8_t(0x0e));
        put(component + tl::SEASONS_BEGIN, uint64_t(seasons));
        put(component + tl::SEASONS_END, uint64_t(seasons + 3 * tl::SEASON_RECORD));
        put(component + tl::SEASON_INDEX, uint32_t(1));
        uintptr_t slot = slots, act = acts;
        auto calendar = [&](uintptr_t cal, size_t races, size_t others) {
            put(cal + tl::ACTIVITIES_BEGIN, uint64_t(slot));
            for (size_t i = 0; i < races + others; i++, slot += tl::ACTIVITY_SLOT, act += 0x20) {
                put(slot + tl::SLOT_ACTIVITY, uint64_t(act));
                put(act + tl::ACTIVITY_DEF, uint64_t(i < races ? race_def : other_def));
            }
            put(cal + tl::ACTIVITIES_END, uint64_t(slot));
        };
        uintptr_t current = seasons + tl::SEASON_RECORD;
        put(current + tl::DRIVER_CALENDARS_BEGIN, uint64_t(calendars));
        put(current + tl::DRIVER_CALENDARS_END, uint64_t(calendars + 3 * tl::DRIVER_CALENDAR));
        calendar(calendars, 30, 5);
        calendar(calendars + tl::DRIVER_CALENDAR, 32, 9);
        calendar(calendars + 2 * tl::DRIVER_CALENDAR, 0, 0);
        uintptr_t previous = seasons;
        put(previous + tl::DRIVER_CALENDARS_BEGIN, uint64_t(calendars + 3 * tl::DRIVER_CALENDAR));
        put(previous + tl::DRIVER_CALENDARS_END, uint64_t(calendars + 4 * tl::DRIVER_CALENDAR));
        calendar(calendars + 3 * tl::DRIVER_CALENDAR, 50, 0);
        expect(tl::race_weekends(component, read) == 32,
               "race weekends: the busiest driver calendar of the current season record, RaceWeekend activities only");
        put(component + tl::SEASON_INDEX, uint32_t(0));
        expect(tl::race_weekends(component, read) == 50, "race weekends follow the component's current season index");
        put(component + tl::SEASON_INDEX, uint32_t(2));
        expect(tl::race_weekends(component, read) == 0, "a season record without driver calendars reads as unknown");
        put(component + tl::SEASON_INDEX, uint32_t(3));
        expect(tl::race_weekends(component, read) == 0, "a season index past the records reads as unknown");
        put(component + tl::SEASON_INDEX, uint32_t(1));
        calendar(calendars + tl::DRIVER_CALENDAR, 65, 0);
        expect(tl::race_weekends(component, read) == 0, "more than 64 race weekends is not a real season and reads as unknown");
        put(component + tl::SEASONS_END, uint64_t(seasons + 0x81));
        expect(tl::race_weekends(component, read) == 0, "a season record vector that is not whole records reads as unknown");
        expect(tl::race_weekends(base + 0x3ff00, read) == 0, "an unreadable component reads as unknown");
    }

    {
        tl::Load l;
        expect(tl::fresh(l, 1, 0), "an empty calendar (a new load) starts over");
        tl::reset(l, 1, 3, 24);
        expect(tl::enter(l, 0, 7), "an entry's first match picks a row");
        expect(!tl::enter(l, 0, 7), "the entry's other matches continue the walk");
        expect(tl::enter(l, 1, 7), "the next entry picks again");
        expect(!tl::fresh(l, 1, 1) && tl::fresh(l, 1, 0) && tl::fresh(l, 2, 1), "a new load or another component starts over");
        tl::reset(l, 2, 3, 24);
        expect(l.component == 2 && l.kept == 0 && l.entry == UINT64_MAX, "a reset clears the load for the new component");
        tl::Load d = tl::finish(l, 3);
        expect(d.component == 0 && l.component == 0 && l.rows.empty(),
               "finishing another component reports nothing and clears the state");
    }

    expect(tl::season_events(24) == 24 && tl::season_events(0) == 0 && tl::season_events(0x10000) == 0,
           "the season event list length is read when it is 1..255");
    expect(tl::limit_for(24) == 24 && tl::limit_for(0) == 64, "the bound is the season's length, or 64");
    expect(tl::limit_for(24, 32) == 32 && tl::limit_for(24, 16) == 24 && tl::limit_for(0, 32) == 32,
           "the bound is the larger of the event list length and the race weekends");
    expect(tl::last_entry(4, 5) && !tl::last_entry(3, 5), "the last stored entry is index count - 1");
    expect(tl::entries(0x1000, 0x1000 + 3 * tl::ENTRY) == 3 && tl::entries(0x2000, 0x1000) == 0,
           "calendar size from begin and end");

    tl::SaveLog log;
    expect(log.changed(0xa, 24), "the first save of a component is logged");
    expect(!log.changed(0xa, 24), "a save with the same count is not logged again");
    expect(log.changed(0xa, 25), "a save with a new count is logged");
    expect(log.changed(0xb, 24), "another component's first save is logged");

    tl::Load shown;
    tl::reset(shown, 0x1234, 65535, 24);
    shown.dropped = 65511;
    shown.extra = 216;
    std::string line = tl::load_line(0x1234, 65535, 24, &shown);
    expect(line.find("65535 stored entries -> 24 calendar events (season event list 24)") != std::string::npos &&
               line.find("216 more matching events") != std::string::npos &&
               line.find("blown up (more than 24 entries)") != std::string::npos &&
               line.find("65511 stored entries dropped") != std::string::npos,
           "the load line names the counts, the season bound, the skipped matches and the dropped entries");
    tl::Load clean;
    tl::reset(clean, 0x1234, 24, 24);
    expect(tl::load_line(0x1234, 24, 24, &clean).find("(season event list 24), no repeats") != std::string::npos,
           "a clean load says no repeats");
    expect(tl::load_line(0x1234, 5, 50, nullptr).find("5 stored entries -> 50 calendar events") != std::string::npos,
           "the unguarded line names the counts");
    expect(tl::save_line(0x1234, 24).find("24 calendar events") != std::string::npos, "the save line names the count");

    expect(swofty_core::guards::switch_off("0") && swofty_core::guards::switch_off("off"),
           "SWOFTY_TRACK_LIST_GUARD=0 or off turns it off");
    expect(!swofty_core::guards::switch_off("1") && !swofty_core::guards::switch_off("") &&
               !swofty_core::guards::switch_off(nullptr),
           "anything else leaves it on");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
