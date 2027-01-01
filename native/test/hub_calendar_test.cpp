// Host-native unit test for the core's career hub calendar diagnostic (native/src/core/career/hub_calendar_logic.hpp).
// Built and run by native/test/run_tests.sh hub_calendar.

#include "core/career/hub_calendar_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>

namespace hc = runtime::hub_calendar;

static int failed = 0;

static void expect(bool ok, const std::string &what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok)
        failed++;
}

struct Memory {
    std::map<uint64_t, uint8_t> bytes;

    template <class T> void put(uint64_t at, T v)
    {
        uint8_t b[sizeof(T)];
        std::memcpy(b, &v, sizeof(T));
        for (size_t i = 0; i < sizeof(T); ++i)
            bytes[at + i] = b[i];
    }
};

static bool read(uint64_t at, void *out, size_t n, void *user)
{
    auto *m = static_cast<Memory *>(user);
    auto *o = static_cast<uint8_t *>(out);
    for (size_t i = 0; i < n; ++i) {
        auto it = m->bytes.find(at + i);
        if (it == m->bytes.end())
            return false;
        o[i] = it->second;
    }
    return true;
}

constexpr hc::Layout L{0x50, 0x58, 0x0a, 0x0c, 0x10, 0x08, 0x10, 0x12};
constexpr uint64_t CAL = 0x10000, LIST = 0x20000, ITEMS = 0x30000, DEFS = 0x40000;

struct Def {
    uint16_t id;
    uint8_t type;
    uint16_t duration;
};

static void calendar(Memory &m, const std::vector<std::pair<uint16_t, uint8_t>> &items, const std::vector<Def> &defs,
                     const std::vector<int> &def_of)
{
    for (size_t d = 0; d < defs.size(); ++d) {
        uint64_t at = DEFS + d * 0x100;
        m.put<uint16_t>(at + 0x08, defs[d].id);
        m.put<uint8_t>(at + 0x10, defs[d].type);
        m.put<uint16_t>(at + 0x12, defs[d].duration);
    }
    for (size_t i = 0; i < items.size(); ++i) {
        uint64_t at = ITEMS + i * 0x20;
        m.put<uint64_t>(at, 0x1456d10d0ull);
        m.put<uint16_t>(at + 0x0a, items[i].first);
        m.put<uint8_t>(at + 0x0c, items[i].second);
        m.put<uint64_t>(at + 0x10, DEFS + uint64_t(def_of[i]) * 0x100);
        m.put<uint64_t>(LIST + i * 16, 0);
        m.put<uint64_t>(LIST + i * 16 + 8, at);
    }
    m.put<uint64_t>(CAL + 0x50, LIST);
    m.put<uint64_t>(CAL + 0x58, LIST + items.size() * 16);
}

static void secret_meeting_on_p1()
{
    Memory m;
    std::vector<Def> defs{{12, hc::RACE_WEEKEND, 4}, {37, hc::SECRET_MEETING, 1}, {3, 0x06, 30}, {40, 0x0b, 2}};
    calendar(m, {{243, 1}, {243, 1}, {244, 1}, {246, 1}, {250, 1}}, defs, {2, 0, 1, 0, 3});
    std::vector<hc::Item> today;
    size_t total = 0;
    expect(hc::collect(CAL, 244, L, read, &m, today, &total), "a readable calendar collects");
    expect(total == 5, "it counts every calendar item");
    expect(today.size() == 3, "it keeps the items running today and stops at the first that starts later");
    expect(today.size() == 3 && today[0].type == 0x06 && today[0].last == 272, "a 30-day FreeTime runs days 243-272");
    expect(today.size() == 3 && today[1].type == hc::RACE_WEEKEND && today[1].first == 243 && today[1].last == 246,
           "the race weekend runs days 243-246");
    expect(today.size() == 3 && today[2].type == hc::SECRET_MEETING && today[2].first == 244 && today[2].last == 244,
           "the secret meeting is on day 244 only");
    hc::Decision d = hc::decide(today, false);
    expect(d.verdict == hc::Verdict::stay && d.by == 1,
           "FreeTime does not decide, so the race weekend ahead of the meeting keeps the hub");
    expect(hc::describe(d, today, false) == "stay in the hub (item 2, RaceWeekend, decides)",
           "the decision names its item: " + hc::describe(d, today, false));
}

static void meeting_inserted_ahead()
{
    Memory m;
    std::vector<Def> defs{{37, hc::SECRET_MEETING, 1}, {12, hc::RACE_WEEKEND, 4}};
    calendar(m, {{244, 1}, {244, 1}}, defs, {0, 1});
    std::vector<hc::Item> today;
    hc::collect(CAL, 244, L, read, &m, today);
    hc::Decision d = hc::decide(today, false);
    expect(d.verdict == hc::Verdict::team_hq && d.by == 0,
           "a secret meeting inserted ahead of the race weekend on its day sends the hub to Team HQ");
    expect(hc::describe(d, today, false) == "go to Team HQ (item 1, NSCSSM, decides)",
           "and the decision line says so: " + hc::describe(d, today, false));
}

static void states_and_edges()
{
    Memory m;
    std::vector<Def> defs{{37, hc::SECRET_MEETING, 1}, {12, hc::RACE_WEEKEND, 4}, {9, 0x09, 1}, {5, 0x05, 1}, {0xffff, 0x0f, 1}};
    calendar(m, {{244, 0}, {244, 1}}, defs, {0, 1});
    std::vector<hc::Item> today;
    hc::collect(CAL, 244, L, read, &m, today);
    expect(hc::decide(today, false).verdict == hc::Verdict::stay, "an item not in state 1 does not decide");
    expect(hc::decide(today, true).verdict == hc::Verdict::season_end && hc::decide(today, true).by == -1,
           "a season that is over answers the end of the season");
    expect(hc::decide({}, false).verdict == hc::Verdict::team_hq && hc::decide({}, false).by == -1,
           "nothing running today answers Team HQ");
    expect(hc::describe(hc::decide({}, false), {}, false) == "go to Team HQ (no running activity decides)",
           "and says no activity decided");

    Memory p;
    calendar(p, {{244, 1}, {244, 1}, {244, 1}}, defs, {4, 2, 3});
    hc::collect(CAL, 244, L, read, &p, today);
    hc::Decision d = hc::decide(today, false);
    expect(d.verdict == hc::Verdict::press && d.by == 1, "a definition without an id is skipped; a press interview answers 2");

    for (uint8_t t : {uint8_t(2), uint8_t(6), uint8_t(8), uint8_t(14)})
        expect(!hc::deciding(t), std::string(hc::type_name(t)) + " never decides");
    expect(hc::deciding(hc::SECRET_MEETING) && hc::deciding(hc::CONTRACT_EVENT) && hc::deciding(hc::RACE_WEEKEND),
           "secret meetings, contract events and race weekends decide");
    expect(!hc::deciding(hc::TYPE_COUNT), "an unknown type never decides");
}

static void unreadable()
{
    Memory m;
    std::vector<hc::Item> today;
    expect(!hc::collect(CAL, 1, L, read, &m, today), "a calendar that doesn't read reports false");
    m.put<uint64_t>(CAL + 0x50, LIST);
    m.put<uint64_t>(CAL + 0x58, LIST + 8);
    expect(!hc::collect(CAL, 1, L, read, &m, today), "a list whose size is not whole slots reports false");
    m.put<uint64_t>(CAL + 0x58, LIST + 16 * (hc::MAX_ITEMS + 1));
    expect(!hc::collect(CAL, 1, L, read, &m, today), "a list longer than MAX_ITEMS reports false");
    m.put<uint64_t>(CAL + 0x58, LIST + 32);
    m.put<uint64_t>(LIST + 8, 0);
    m.put<uint64_t>(LIST + 24, 0x99999);
    expect(hc::collect(CAL, 1, L, read, &m, today) && today.empty(), "null and unreadable items are skipped");
}

static void lines()
{
    hc::Item i;
    i.at = 0x1f2a3b4c0;
    i.vtable = 0x1456d10d0;
    i.def = 0x100;
    i.first = 244;
    i.last = 244;
    i.id = 37;
    i.type = hc::SECRET_MEETING;
    i.state = 1;
    expect(hc::describe(i) == "NSCSSM (0x10) days 244-244 state 1 id 37 at 0x1f2a3b4c0 vt 0x1456d10d0",
           "an item line: " + hc::describe(i));
    i.id = hc::NO_ID;
    i.type = 0x40;
    expect(hc::describe(i) == "unknown (0x40) days 244-244 state 1 id -1 at 0x1f2a3b4c0 vt 0x1456d10d0",
           "an unknown type and a missing id: " + hc::describe(i));
    expect(hc::HUB == 0x42843edbu, "the hub state's flow hash");
}

static void session_watch()
{
    expect(hc::SESSION == 0x1505f42au && hc::UNLOAD == 0xd432de2du, "the session and unload states' flow hashes");
    hc::SessionWatch w;
    uint64_t ms = 0, hub = 0;
    expect(!w.ended(100, ms, hub), "an end without a start reports nothing");

    w.started(15055002280ull);
    w.hub(15055002825ull);
    expect(w.ended(15055002870ull, ms, hub) && ms == 590 && hub == 545,
           "MorisGrimes' P1: the hub opened 545 ms in and the session ended 590 ms after start");
    expect(!w.ended(15055002900ull, ms, hub), "one end per start");

    w.started(1000);
    w.hub(1000);
    expect(!w.ended(400000, ms, hub) && ms == 399000, "a healthy session that ran for minutes is not reported");

    w.started(5000);
    w.hub(5000);
    expect(!w.ended(5000 + hc::FAST_END_MS, ms, hub), "an end at FAST_END_MS is not reported");

    w.started(9000);
    expect(!w.ended(9300, ms, hub), "a session without the career hub (Grand Prix, Time Trial) is not reported");

    w.hub(9400);
    w.started(10000);
    expect(!w.ended(10100, ms, hub), "a hub entry outside the session does not arm the next one");

    w.started(20000);
    w.hub(20100);
    w.hub(20900);
    expect(w.ended(21000, ms, hub) && hub == 100, "the first hub entry of the session counts");

    w.started(30000);
    w.hub(30200);
    w.started(30500);
    expect(!w.ended(30600, ms, hub), "a restart starts the session over without its hub");
}

static void weekends()
{
    hc::Weekend stuck{4, 17, hc::WEEKEND_IN_PROGRESS, 0, 7, 0, "practice_1", "game/silverstone"};
    expect(hc::never_ran(stuck), "a weekend in progress with no session complete never ran");
    expect(hc::describe(stuck) == "round 4/17, weekend in progress, current session 1 of 7 (practice_1), 0 of 7 sessions "
                                  "complete, track game/silverstone",
           "the stuck weekend's line: " + hc::describe(stuck));

    hc::Weekend next{5, 17, hc::WEEKEND_NOT_STARTED, 0, 7, 0, "practice_1", "game/hungaroring"};
    expect(!hc::never_ran(next), "a weekend not started yet is not stuck");

    hc::Weekend done{3, 17, hc::WEEKEND_COMPLETE, 6, 7, 7, "race", "game/austria"};
    expect(!hc::never_ran(done), "a complete weekend is not stuck");
    expect(hc::describe(done) == "round 3/17, weekend complete, current session 7 of 7 (race), 7 of 7 sessions complete, "
                                 "track game/austria",
           "a complete weekend's line: " + hc::describe(done));

    hc::Weekend mid{4, 17, hc::WEEKEND_IN_PROGRESS, 1, 7, 1, "practice_2", ""};
    expect(!hc::never_ran(mid), "a weekend with a session complete ran");
    expect(hc::describe(mid).find("track unknown") != std::string::npos, "a track not read says unknown");

    hc::Weekend ran{2, 32, hc::WEEKEND_IN_PROGRESS, 6, 7, 7, "race", "game/melbourne", true};
    expect(hc::describe_loop(ran) == "round 2/32, Weekend.progress_state 1 (in progress), current_session 6 of 7 (race) "
                                     "completion complete, 7 of 7 sessions complete",
           "the load loop line: " + hc::describe_loop(ran));
    ran.current_complete = false;
    ran.sessions = 0;
    expect(hc::describe_loop(ran) == "round 2/32, Weekend.progress_state 1 (in progress), its sessions do not read",
           "the load loop line without sessions: " + hc::describe_loop(ran));

    hc::Weekend odd{1, 1, 7, 0, 2, 0, "", ""};
    expect(hc::never_ran(odd) && hc::progress_name(7) == "progress state 7",
           "an unknown progress state with nothing complete counts as started and names its value");

    hc::Weekend unread{1, 1, hc::WEEKEND_IN_PROGRESS, 0, 0, 0, "", ""};
    expect(!hc::never_ran(unread), "a weekend whose sessions do not read is not called stuck");
    expect(hc::describe(unread) == "round 1/1, weekend in progress, its sessions do not read, track unknown",
           "an unread session list: " + hc::describe(unread));
}

static void adds()
{
    expect(hc::logs_add(hc::SECRET_MEETING) && hc::logs_add(hc::CONTRACT_EVENT) && !hc::logs_add(hc::RACE_WEEKEND),
           "secret meetings and contract events are logged, other adds are not");
    hc::AddLog a;
    expect(a.fresh(CAL, hc::SECRET_MEETING, 245), "the first add logs");
    expect(!a.fresh(CAL, hc::SECRET_MEETING, 245), "the same add again does not");
    expect(a.fresh(CAL, hc::SECRET_MEETING, 246), "another day logs");
    expect(a.fresh(CAL + 0xc8, hc::SECRET_MEETING, 246), "another calendar logs");
}

static void season_break_over_weekend()
{
    Memory m;
    std::vector<Def> defs{
        {40, hc::RACE_WEEKEND, 4}, {36, hc::SEASON_BREAK, 15}, {41, hc::RACE_WEEKEND, 4}, {42, hc::RACE_WEEKEND, 4}};
    calendar(m, {{162, 2}, {166, 1}, {169, 1}, {197, 0}}, defs, {0, 1, 2, 3});
    std::vector<hc::Item> today;
    expect(hc::collect(CAL, 170, L, read, &m, today) && today.size() == 2, "Fizzywoo's round 12, day 170: two items run today");
    expect(today.size() == 2 && today[0].type == hc::SEASON_BREAK && today[0].first == 166 && today[0].last == 180 &&
               today[0].id == 36,
           "item 1 is the 15-day SeasonBreak, days 166-180, id 36");
    expect(today.size() == 2 && today[1].type == hc::RACE_WEEKEND && today[1].first == 169 && today[1].last == 172 &&
               today[1].id == 41,
           "item 2 is the round 12 race weekend, days 169-172, id 41");
    hc::Decision d = hc::decide(today, false);
    expect(hc::describe(d, today, false) == "go to Team HQ (item 1, SeasonBreak, decides)",
           "the break decides Team HQ, as the 1.9.88 log read: " + hc::describe(d, today, false));

    hc::BreakFix f = hc::breaks_before_weekend(today, false);
    expect(f.breaks.size() == 1 && f.breaks[0] == 0 && f.weekend == 1, "the fix names the break ahead of the started weekend");
    expect(hc::breaks_before_weekend(today, true).weekend == -1, "nothing to do when the season is over");

    m.put<uint8_t>(today[0].at + L.item_state, hc::IGNORED);
    hc::collect(CAL, 170, L, read, &m, today);
    d = hc::decide(today, false);
    expect(d.verdict == hc::Verdict::stay && hc::describe(d, today, false) == "stay in the hub (item 2, RaceWeekend, decides)",
           "with the break ignored the weekend keeps the hub: " + hc::describe(d, today, false));
    expect(hc::breaks_before_weekend(today, false).weekend == -1 && hc::breaks_before_weekend(today, false).breaks.empty(),
           "the next session of the weekend finds nothing to do");

    for (uint16_t day : {uint16_t(166), uint16_t(168), uint16_t(173), uint16_t(180)}) {
        Memory q;
        calendar(q, {{162, 2}, {166, 1}, {169, 0}, {197, 0}}, defs, {0, 1, 2, 3});
        hc::collect(CAL, day, L, read, &q, today);
        expect(hc::breaks_before_weekend(today, false).weekend == -1,
               "a break with no started weekend running on day " + std::to_string(day) + " is left");
    }
}

static void season_break_left_alone()
{
    std::vector<Def> defs{{36, hc::SEASON_BREAK, 15}, {10, hc::RACE_WEEKEND, 4}, {37, hc::SECRET_MEETING, 1}, {40, 0x0b, 10},
                          {14, hc::RACE_WEEKEND, 4},  {6, hc::RACE_WEEKEND, 4}};
    std::vector<hc::Item> today;

    Memory primitive;
    calendar(primitive, {{343, 1}}, defs, {4});
    hc::collect(CAL, 344, L, read, &primitive, today);
    expect(hc::describe(hc::decide(today, false), today, false) == "stay in the hub (item 1, RaceWeekend, decides)" &&
               hc::breaks_before_weekend(today, false).weekend == -1,
           "Primitive's day 344, one race weekend: stays, nothing to do");

    Memory tutusenna;
    calendar(tutusenna, {{22, 1}}, defs, {5});
    hc::collect(CAL, 23, L, read, &tutusenna, today);
    expect(hc::decide(today, false).verdict == hc::Verdict::stay && hc::breaks_before_weekend(today, false).weekend == -1,
           "tutusenna's day 23, one race weekend: stays, nothing to do");

    Memory first;
    calendar(first, {{164, 1}, {166, 1}}, defs, {1, 0});
    hc::collect(CAL, 166, L, read, &first, today);
    expect(hc::decide(today, false).verdict == hc::Verdict::stay && hc::breaks_before_weekend(today, false).weekend == -1,
           "a weekend that starts before the break (2013 round 10, days 164-167) decides first and is left");

    Memory meeting;
    calendar(meeting, {{166, 1}, {169, 1}, {169, 1}}, defs, {0, 2, 1});
    hc::collect(CAL, 169, L, read, &meeting, today);
    expect(today.size() == 3 && hc::breaks_before_weekend(today, false).weekend == -1,
           "a break with a secret meeting ahead of the weekend is left: ignoring it would not keep the hub");

    Memory twice;
    calendar(twice, {{166, 4}, {169, 2}, {176, 1}}, defs, {0, 1, 1});
    hc::collect(CAL, 177, L, read, &twice, today);
    expect(hc::decide(today, false).verdict == hc::Verdict::stay && hc::breaks_before_weekend(today, false).weekend == -1,
           "2020's second round in the break (days 176-179) finds the break already ignored");

    Memory two;
    calendar(two, {{160, 1}, {166, 1}, {169, 1}}, defs, {0, 0, 1});
    hc::collect(CAL, 170, L, read, &two, today);
    hc::BreakFix f = hc::breaks_before_weekend(today, false);
    expect(f.breaks.size() == 2 && f.weekend == 2, "every started break ahead of the weekend is named");

    hc::Item i;
    i.def = 0x100;
    i.id = 36;
    i.type = hc::SEASON_BREAK;
    i.state = hc::STARTED;
    expect(hc::counts(i), "a started season break with an id counts");
    i.state = hc::IGNORED;
    expect(!hc::counts(i), "an ignored one does not");
}

static void season_break_over_team_hq()
{
    std::vector<Def> defs{{40, hc::RACE_WEEKEND, 4},
                          {36, hc::SEASON_BREAK, 15},
                          {41, hc::RACE_WEEKEND, 4},
                          {42, hc::RACE_WEEKEND, 4},
                          {50, 0x0b, 10},
                          {9, 0x09, 1}};
    std::vector<hc::Item> today;

    Memory m;
    calendar(m, {{161, 2}, {166, 4}, {168, 2}, {189, 0}}, defs, {0, 1, 2, 3});
    expect(hc::collect(CAL, 172, L, read, &m, today) && today.size() == 1 && today[0].type == hc::SEASON_BREAK &&
               today[0].state == hc::IGNORED,
           "szariq_'s Team HQ after round 12 (days 168-171), day 172: only the ignored break 166-180 runs");
    expect(hc::advance_blocker(today) == 0 &&
               hc::describe_advance(today) == "Team HQ's Advance is off (item 1, SeasonBreak, keeps it off)",
           "the ignored break keeps Advance off: " + hc::describe_advance(today));
    expect(hc::decide(today, false).verdict == hc::Verdict::team_hq, "and the hub check, which needs state 1, ignores it");
    std::vector<hc::BreakMove> mv = hc::ended_breaks(today, 172);
    expect(mv.size() == 1 && mv[0].item == 0 && mv[0].first == 157, "the move puts the break on days 157-171");

    m.put<uint16_t>(today[0].at + L.item_day, mv[0].first);
    hc::collect(CAL, 172, L, read, &m, today);
    expect(today.empty() && hc::advance_blocker(today) == -1 &&
               hc::describe_advance(today) == "Team HQ's Advance is on (nothing running today keeps it off)",
           "after the move nothing runs on day 172 and Advance is on");
    hc::collect(CAL, 190, L, read, &m, today);
    expect(today.size() == 1 && today[0].type == hc::RACE_WEEKEND && today[0].first == 189,
           "round 13 still collects past the moved break, which now sits out of day order");
    expect(hc::ended_breaks(today, 190).empty(), "and its weekend is left alone");

    Memory twice;
    calendar(twice, {{166, 4}, {169, 2}, {176, 0}}, defs, {1, 2, 3});
    hc::collect(CAL, 173, L, read, &twice, today);
    mv = hc::ended_breaks(today, 173);
    expect(mv.size() == 1 && mv[0].first == 158, "2020's first round in the break done, day 173: the break moves to 158-172");
    twice.put<uint16_t>(today[0].at + L.item_day, mv[0].first);
    hc::collect(CAL, 177, L, read, &twice, today);
    expect(today.size() == 1 && today[0].first == 176 && hc::breaks_before_weekend(today, false).weekend == -1,
           "and its second round (days 176-179) runs with no break");

    Memory weekend;
    calendar(weekend, {{166, 4}, {168, 1}}, defs, {1, 2});
    hc::collect(CAL, 171, L, read, &weekend, today);
    expect(today.size() == 2 && hc::ended_breaks(today, 171).empty(),
           "on the weekend's own days the race weekend keeps Advance off and the break is left");

    Memory started;
    calendar(started, {{166, 1}}, defs, {1});
    hc::collect(CAL, 172, L, read, &started, today);
    expect(hc::advance_blocker(today) == 0 && hc::ended_breaks(today, 172).empty(),
           "a break in state 1 keeps Advance off and is left to the game's break flow");

    Memory dynamic;
    calendar(dynamic, {{166, 4}, {170, 1}}, defs, {1, 4});
    hc::collect(CAL, 172, L, read, &dynamic, today);
    expect(today.size() == 2 && hc::ended_breaks(today, 172).empty(),
           "a break ignored inside a running DynamicBreak, the game's own case, is left");

    Memory press;
    calendar(press, {{166, 4}, {172, 1}}, defs, {1, 5});
    hc::collect(CAL, 172, L, read, &press, today);
    std::vector<hc::BreakMove> p = hc::ended_breaks(today, 172);
    expect(hc::advance_blocker(today) == 0 && p.size() == 1 && p[0].item == 0,
           "a press interview does not keep Advance off, so the break beside it still moves");

    Memory early;
    calendar(early, {{0, 4}}, defs, {1});
    hc::collect(CAL, 10, L, read, &early, today);
    expect(today.size() == 1 && hc::ended_breaks(today, 10).empty(), "a break longer than the days before today is left");

    for (uint8_t t : {hc::END_SEASON, hc::RACE_WEEKEND, hc::DYNAMIC_BREAK, hc::SEASON_BREAK})
        expect(hc::blocks_advance(t), std::string(hc::type_name(t)) + " keeps Advance off");
    for (uint8_t t : {uint8_t(0x09), hc::CONTRACT_EVENT, hc::SECRET_MEETING, uint8_t(0x06)})
        expect(!hc::blocks_advance(t), std::string(hc::type_name(t)) + " does not");
}

static void dynamic_break_over_added_round()
{
    std::vector<Def> defs{{90, hc::DYNAMIC_BREAK, 24}, {6, hc::RACE_WEEKEND, 4}};
    std::vector<hc::Item> today;

    Memory m;
    calendar(m, {{96, 1}, {99, 1}}, defs, {0, 1});
    hc::collect(CAL, 100, L, read, &m, today);
    expect(hc::describe(hc::decide(today, false), today, false) == "go to Team HQ (item 1, DynamicBreak, decides)",
           "andreaa_5107's round 8, day 100: the DynamicBreak 96-119 decides");
    hc::BreakFix f = hc::breaks_before_weekend(today, false);
    expect(f.breaks.size() == 1 && f.breaks[0] == 0 && f.weekend == 1, "the fix names the DynamicBreak ahead of the weekend");

    m.put<uint8_t>(today[0].at + L.item_state, hc::IGNORED);
    hc::collect(CAL, 100, L, read, &m, today);
    expect(hc::decide(today, false).verdict == hc::Verdict::stay, "with the break ignored the weekend keeps the hub");

    hc::collect(CAL, 103, L, read, &m, today);
    std::vector<hc::BreakMove> mv = hc::ended_breaks(today, 103);
    expect(mv.size() == 1 && mv[0].first == 79, "after the weekend the ignored DynamicBreak moves to days 79-102");
    m.put<uint16_t>(today[0].at + L.item_day, mv[0].first);
    hc::collect(CAL, 103, L, read, &m, today);
    expect(today.empty() && hc::advance_blocker(today) == -1, "and Team HQ's Advance is on");
}

static void finished_weekend_over_next()
{
    std::vector<Def> defs{{12, hc::RACE_WEEKEND, 4}, {14, hc::RACE_WEEKEND, 4}, {36, hc::SEASON_BREAK, 15}, {20, 0x06, 1}};
    hc::Weekend done{2, 32, hc::WEEKEND_COMPLETE, 6, 7, 7, "race", "game/melbourne", true};
    std::vector<hc::Item> today;

    Memory m;
    calendar(m, {{28, 1}, {29, 0}}, defs, {0, 1});
    expect(hc::collect(CAL, 29, L, read, &m, today) && today.size() == 2, "the F2 Revamp round 2, day 29: two weekends run");
    hc::Decision d = hc::decide(today, false);
    expect(hc::describe(d, today, false) == "stay in the hub (item 1, RaceWeekend, decides)",
           "the finished weekend decides the hub: " + hc::describe(d, today, false));
    hc::OverlapFix f = hc::finished_overlap(today, false, done);
    expect(f.finished == 0 && f.next == 1, "the finished weekend and the overlapping one are named");
    m.put<uint8_t>(today[0].at + L.item_state, hc::COMPLETED);
    hc::collect(CAL, 29, L, read, &m, today);
    d = hc::decide(today, false);
    expect(d.verdict == hc::Verdict::team_hq && d.by < 0, "with the first weekend completed the hub moves on");
    expect(hc::finished_overlap(today, false, done).finished == -1, "the next pass finds nothing to do");

    expect(hc::finished_overlap(today, true, done).finished == -1, "nothing to do when the season is over");

    Memory a;
    calendar(a, {{28, 1}, {29, 0}}, defs, {0, 1});
    hc::collect(CAL, 29, L, read, &a, today);
    hc::Weekend running{2, 32, hc::WEEKEND_IN_PROGRESS, 3, 7, 3, "practice_3", "game/melbourne", false};
    expect(hc::finished_overlap(today, false, running).finished == -1, "a weekend not complete is left");
    hc::Weekend partial{2, 32, hc::WEEKEND_COMPLETE, 6, 7, 5, "race", "game/melbourne", true};
    expect(hc::finished_overlap(today, false, partial).finished == -1, "a weekend with sessions not complete is left");
    hc::Weekend unread{2, 32, hc::WEEKEND_COMPLETE, 0, 0, 0, "", "", false};
    expect(hc::finished_overlap(today, false, unread).finished == -1, "a weekend whose sessions do not read is left");

    Memory b;
    calendar(b, {{28, 1}, {32, 0}}, defs, {0, 1});
    hc::collect(CAL, 29, L, read, &b, today);
    expect(today.size() == 1 && hc::finished_overlap(today, false, done).finished == -1,
           "a stock calendar with no second weekend is left");
    hc::collect(CAL, 31, L, read, &b, today);
    expect(hc::finished_overlap(today, false, done).finished == -1, "a weekend that starts after the first ends is left");

    Memory c;
    calendar(c, {{28, 1}, {29, 1}}, defs, {0, 1});
    hc::collect(CAL, 29, L, read, &c, today);
    expect(hc::finished_overlap(today, false, done).finished == -1, "an overlapping weekend that already started is left");

    Memory e;
    calendar(e, {{28, 1}, {29, 0}}, defs, {2, 3});
    hc::collect(CAL, 29, L, read, &e, today);
    expect(hc::finished_overlap(today, false, done).finished == -1, "an overlap that is not a race weekend is left");

    Memory g;
    calendar(g, {{28, 1}, {29, 0}}, defs, {3, 1});
    hc::collect(CAL, 29, L, read, &g, today);
    expect(hc::finished_overlap(today, false, done).finished == -1, "a deciding item that is not a race weekend is left");

    Memory h;
    calendar(h, {{28, 1}, {29, 0}}, {{12, hc::SEASON_BREAK, 4}, {14, hc::RACE_WEEKEND, 4}}, {0, 1});
    hc::collect(CAL, 29, L, read, &h, today);
    expect(hc::finished_overlap(today, false, done).finished == -1, "a season break that decides is left to its own fix");
}

static void more_weekends_than_rounds()
{
    hc::Weekend w;
    w.round = 11;
    w.rounds = 11;
    std::string line = hc::more_weekends_line(24, w, 0, 24, 24, "f1_career_sw_progressive", "swofty.swofty-seasons-progressive");
    expect(line.find("24 race weekends on the career calendar, 11 championship rounds") != std::string::npos &&
               line.find("season length 24") != std::string::npos &&
               line.find("owner swofty.swofty-seasons-progressive") != std::string::npos,
           "more weekends than rounds is named with both numbers, the length and the owner");
    expect(hc::more_weekends_line(11, w, 0, 24, 24, "", "").empty(), "matching counts say nothing");
    w.rounds = 0;
    expect(hc::more_weekends_line(24, w, 0, 24, 24, "", "").empty(), "a season with no rounds read says nothing");
}

static void race_dates_left()
{
    std::vector<Def> defs{{1, hc::START_SEASON, 1},     {2, hc::RACE_WEEKEND, 4}, {3, hc::RACE_WEEKEND, 4},
                          {4, hc::RACE_WEEKEND, 4},     {5, hc::END_SEASON, 1},   {6, hc::SEASON_BREAK, 15},
                          {0xffff, hc::RACE_WEEKEND, 4}};
    hc::RaceDates d;

    Memory healthy;
    calendar(healthy, {{0, 2}, {10, 2}, {20, 0}, {25, 0}, {30, 0}, {60, 0}}, defs, {0, 1, 2, 5, 3, 4});
    expect(hc::race_dates(CAL, 14, L, read, &healthy, d) && d.weekends == 3 && d.left == 2 && d.begun == 1 && !d.past &&
               !d.outside && !d.same_day && !d.unknown && d.first == 0 && d.last == 60,
           "a healthy season after round 1: two dates left, a break is none");
    hc::Weekend w{1, 3, hc::WEEKEND_COMPLETE, 4, 5, 5, "race", "game/melbourne", true};
    std::string line = hc::race_dates_line(d, w, 14, 0, 0);
    expect(line == "[career] race dates: 2 round(s) left (round 1/3, weekend complete), 2 race date(s) left from day 14; season "
                   "days 0 to 60; 3 race weekend(s) on the calendar: 1 started or done, 0 missed, 0 outside the season, 0 on a "
                   "day already counted; 0 unknown item(s); calendar season 0, championship season 0",
           "its line: " + line);
    expect(hc::race_dates(CAL, 20, L, read, &healthy, d) && d.left == 2 && d.waiting_today == 1 && d.later == 1,
           "a race weekend that begins today still counts");
    expect(hc::race_dates(CAL, 21, L, read, &healthy, d) && d.left == 1 && d.past == 1,
           "one whose first day went by without a start is missed, not left");
    expect(hc::race_dates(CAL, 60, L, read, &healthy, d) && !d.left && d.past == 2, "past dates are never dates left");
    expect(hc::race_dates(CAL, 22, L, read, &healthy, d) && d.waiting_today == 1 && !d.begun_today && d.later == 1,
           "a race weekend whose days run without a start is waiting");
    expect(hc::race_dates(CAL, 24, L, read, &healthy, d) && !d.waiting_today, "and no longer after its last day");

    Memory racing;
    calendar(racing, {{0, 2}, {10, 2}, {20, 1}, {30, 0}, {60, 0}}, defs, {0, 1, 2, 3, 4});
    expect(hc::race_dates(CAL, 22, L, read, &racing, d) && d.begun_today == 1 && !d.waiting_today && d.later == 1 && d.begun == 2,
           "a started race weekend is running on its days");
    expect(hc::race_dates(CAL, 24, L, read, &racing, d) && !d.begun_today, "and not after them");

    Memory late;
    calendar(late, {{0, 2}, {10, 2}, {60, 0}, {61, 0}, {400, 0}}, defs, {0, 1, 4, 2, 3});
    expect(hc::race_dates(CAL, 14, L, read, &late, d) && !d.left && !d.later && d.outside == 2 && d.weekends == 3,
           "dates after the season's last day are outside it");

    Memory twice;
    calendar(twice, {{0, 2}, {20, 0}, {20, 0}, {60, 0}}, defs, {0, 1, 2, 4});
    expect(hc::race_dates(CAL, 14, L, read, &twice, d) && d.left == 1 && d.same_day == 1, "two on one day are one date");

    Memory moved;
    calendar(moved, {{30, 0}, {5, 4}, {20, 0}, {60, 0}, {0, 2}}, defs, {1, 5, 2, 4, 0});
    expect(hc::race_dates(CAL, 14, L, read, &moved, d) && d.left == 2, "a list out of day order counts in full");

    Memory odd;
    calendar(odd, {{0, 2}, {20, 0}, {30, 0}}, defs, {0, 6, 2});
    odd.put<uint64_t>(LIST + 2 * 16 + 8, 0);
    expect(hc::race_dates(CAL, 14, L, read, &odd, d) && !d.left && d.unknown == 2 && d.last == -1,
           "an item without an id and one that does not read are unknown, and a season with no last day says so");
    line = hc::race_dates_line(d, w, 14, 0, -1);
    expect(line.find("season days 0 to unknown") != std::string::npos &&
               line.find("championship season unknown") != std::string::npos && line.find("differ") == std::string::npos,
           "what does not read is called unknown: " + line);

    Memory none;
    expect(!hc::race_dates(CAL, 14, L, read, &none, d), "a calendar that does not read is not counted");
    none.put<uint64_t>(CAL + 0x50, LIST);
    none.put<uint64_t>(CAL + 0x58, LIST + 16 * (hc::MAX_ITEMS + 1));
    expect(!hc::race_dates(CAL, 14, L, read, &none, d), "nor is one longer than MAX_ITEMS");
}

static void whose_calendar()
{
    constexpr uint64_t SEASON = 0x1000, LISTED = 0x100000;
    const uint32_t own = 0x01230001, other = 0x01240001, none = 0x01250001;
    std::vector<Def> defs{{1, hc::START_SEASON, 1}, {2, hc::RACE_WEEKEND, 4}, {3, hc::RACE_WEEKEND, 4}, {5, hc::END_SEASON, 1}};
    auto fill = [&](Memory &m, uint64_t size, const std::vector<std::pair<uint32_t, size_t>> &owners) {
        calendar(m, {{0, 2}, {10, 2}, {20, 0}, {60, 0}}, defs, {0, 1, 2, 3});
        for (size_t i = 0; i < owners.size(); ++i) {
            uint64_t at = LISTED + i * size;
            m.put<uint64_t>(at + 0x50, LIST);
            m.put<uint64_t>(at + 0x58, LIST + 16 * owners[i].second);
            m.put<uint32_t>(at + hc::CALENDAR_OWNER, owners[i].first);
        }
    };
    Memory team;
    fill(team, hc::TEAM_CALENDAR_SIZE, {{other, 2}, {own, 4}, {none, 3}});
    team.put<uint64_t>(SEASON + hc::TEAM_CALENDARS_BEGIN, LISTED);
    team.put<uint64_t>(SEASON + hc::TEAM_CALENDARS_END, LISTED + 3 * hc::TEAM_CALENDAR_SIZE);
    hc::CalendarList l = hc::team_calendars(SEASON, read, &team);
    hc::CalendarPick p = hc::pick_calendar(l, &own, 14, L, read, &team);
    expect(hc::list_reads(l) && p.at == LISTED + hc::TEAM_CALENDAR_SIZE && p.calendars == 3 && p.read == 3 && p.least == 1 &&
               p.most == 2,
           "My Team: the calendar of the player's team");
    hc::RaceDates d;
    expect(hc::race_dates(p.at, 14, L, read, &team, d) && d.weekends == 2 && d.left == 1 && d.first == 0 && d.last == 60,
           "which holds its race dates");
    std::string text = hc::source_text("team", p, hc::Source::player);
    expect(text == "; source: team calendars, the player's (1 with the player's key, 3 of 3 read, 1 to 2 race weekends each)",
           "named in the line" + text);
    const uint32_t absent = 0x0fff0001, renumbered = own ^ 0x0500;
    expect(!hc::pick_calendar(l, &absent, 14, L, read, &team).at, "a team with no calendar gets none, not another team's");
    expect(hc::pick_calendar(l, &renumbered, 14, L, read, &team).at == p.at, "the key's second byte does not count");
    team.put<uint32_t>(LISTED + 2 * hc::TEAM_CALENDAR_SIZE + hc::CALENDAR_OWNER, renumbered);
    p = hc::pick_calendar(l, &own, 14, L, read, &team);
    expect(p.matches == 2 && p.at == LISTED + hc::TEAM_CALENDAR_SIZE, "two teams that differ only there are counted");
    p = hc::pick_calendar(l, nullptr, 14, L, read, &team);
    expect(!p.matches, "with no owner none matches");
    expect(p.at == LISTED + hc::TEAM_CALENDAR_SIZE, "with no owner the first one with the most race weekends");
    text = hc::source_text("driver", p, hc::Source::fullest);
    expect(text.find("driver calendars, the one with the most race weekends (3 of 3") != std::string::npos, "said so" + text);

    Memory drivers;
    fill(drivers, 0xc8, {{other, 1}, {own, 4}});
    expect(hc::pick_calendar({LISTED, LISTED + 2 * 0xc8, 0xc8, 0xc0}, nullptr, 14, L, read, &drivers).at == LISTED + 0xc8,
           "two human drivers: the fullest driver calendar");
    expect(hc::pick_calendar({LISTED, LISTED + 3 * 0xc8, 0xc8, 0xc0}, nullptr, 14, L, read, &drivers).read == 2,
           "one that does not read is counted apart");

    Memory empty;
    expect(!hc::list_reads(hc::team_calendars(SEASON, read, &empty)) && !hc::list_reads(hc::team_calendars(0, read, &team)),
           "a season that does not read has no list");
    team.put<uint64_t>(SEASON + hc::TEAM_CALENDARS_END, LISTED);
    expect(!hc::list_reads(hc::team_calendars(SEASON, read, &team)), "nor has an empty one");
    team.put<uint64_t>(SEASON + hc::TEAM_CALENDARS_END, LISTED + hc::TEAM_CALENDAR_SIZE + 8);
    l = hc::team_calendars(SEASON, read, &team);
    expect(!hc::list_reads(l) && !hc::pick_calendar(l, &own, 14, L, read, &team).calendars, "nor one of another size");
}

static void two_human_drivers()
{
    constexpr uint64_t LISTED = 0x100000, SIZE = 0xc8, SPAN = 0x4000;
    const uint32_t host = 0x01230001, guest = 0x01240001, ai = 0x01250001;
    using Items = std::vector<std::pair<uint16_t, uint8_t>>;
    struct Owner {
        uint32_t key;
        Items weekends;
    };
    auto look = [&](const std::vector<Owner> &owners, const std::vector<uint32_t> &humans, uint16_t day = 14) {
        Memory m;
        const Def defs[] = {{1, hc::START_SEASON, 1}, {2, hc::RACE_WEEKEND, 4}, {3, hc::END_SEASON, 1}};
        for (size_t d = 0; d < 3; ++d) {
            m.put<uint16_t>(DEFS + d * 0x100 + 0x08, defs[d].id);
            m.put<uint8_t>(DEFS + d * 0x100 + 0x10, defs[d].type);
            m.put<uint16_t>(DEFS + d * 0x100 + 0x12, defs[d].duration);
        }
        for (size_t c = 0; c < owners.size(); ++c) {
            uint64_t list = LIST + c * SPAN, items = list + SPAN / 2, at = LISTED + c * SIZE;
            size_t n = 0;
            auto add = [&](uint16_t first, uint8_t state, uint64_t def) {
                m.put<uint64_t>(items + n * 0x20, 0x1456d10d0ull);
                m.put<uint16_t>(items + n * 0x20 + 0x0a, first);
                m.put<uint8_t>(items + n * 0x20 + 0x0c, state);
                m.put<uint64_t>(items + n * 0x20 + 0x10, DEFS + def * 0x100);
                m.put<uint64_t>(list + n * 16 + 8, items + n * 0x20);
                ++n;
            };
            add(0, 2, 0);
            for (auto [first, state] : owners[c].weekends)
                add(first, state, 1);
            add(60, 0, 2);
            m.put<uint64_t>(at + 0x50, list);
            m.put<uint64_t>(at + 0x58, list + 16 * n);
            m.put<uint32_t>(at + 0xc0, owners[c].key);
        }
        return hc::human_calendars({LISTED, LISTED + owners.size() * SIZE, SIZE, 0xc0}, humans, day, L, read, &m);
    };
    const Items season{{10, 2}, {20, 0}, {30, 0}};
    const Items fuller{{10, 2}, {20, 0}, {30, 0}, {40, 0}};

    hc::HumanCalendars h = look({{ai, fuller}, {guest, season}, {host, {{30, 0}, {10, 2}, {20, 0}}}}, {host, guest});
    expect(h.found && h.same_days && h.agree && h.dates[0].weekends == 3 && h.dates[0].left == 2,
           "both humans' calendars are taken, not a fuller one of another driver, in any order of days");
    expect(hc::humans_text(h) == "; human drivers: 2, 3 and 3 race weekends, 2 and 2 date(s) left, same days",
           "the line says so" + hc::humans_text(h));

    h = look({{host, season}, {guest, {{10, 2}, {20, 0}, {31, 0}}}}, {host, guest});
    expect(h.found && !h.same_days && !h.agree && h.dates[0].left == h.dates[1].left, "same numbers on another day don't match");
    expect(hc::humans_text(h).ends_with("the days differ, no warning"), "said so" + hc::humans_text(h));
    h = look({{host, season}, {guest, fuller}}, {host, guest});
    expect(h.found && !h.agree && hc::humans_text(h).find("3 and 4 race weekends, 2 and 3 date(s) left") != std::string::npos,
           "a race weekend only one of them has doesn't match");
    h = look({{host, season}, {guest, {{10, 2}, {20, 2}, {30, 0}}}}, {host, guest});
    expect(h.same_days && !h.agree && hc::humans_text(h).ends_with("not the same otherwise, no warning"),
           "nor do the same days in another state");

    h = look({{host, season}, {ai, season}}, {host, guest});
    expect(!h.found && !h.agree && h.matches[0] == 1 && !h.matches[1], "a human without a calendar stops the comparison");
    expect(hc::humans_text(h) == "; human drivers: 2, 1 and 0 calendar(s) with their keys, not compared, no warning", "said so");
    h = look({{host, season}, {guest, season}, {guest ^ 0x0500u, season}}, {host, guest});
    expect(!h.found && !h.agree && h.matches[1] == 2, "so does a key two calendars have");
    h = look({{host, season}, {guest, season}}, {host, host ^ 0x0500u});
    expect(!h.found && !h.agree, "and two humans with one key");
    for (const std::vector<uint32_t> &humans : {std::vector<uint32_t>{}, {host}, {host, guest, ai}}) {
        h = look({{host, season}, {guest, season}, {ai, season}}, humans);
        expect(!h.agree && hc::humans_text(h).ends_with("not compared, no warning"),
               std::to_string(humans.size()) + " human driver(s) are not compared");
    }
}

static void fixes_on_a_team_calendar()
{
    expect(hc::looks_at_teams(true, true), "My Team without driver calendars is looked up among the teams");
    expect(!hc::looks_at_teams(false, true) && !hc::looks_at_teams(false, false) && !hc::looks_at_teams(true, false),
           "a driver career never is, nor is a career whose driver calendars read");

    std::vector<Def> defs{{1, hc::SEASON_BREAK, 15}, {2, hc::RACE_WEEKEND, 4}, {3, hc::RACE_WEEKEND, 4}};
    const uint32_t own = 0x01230001;
    auto today = [&](const std::vector<std::pair<uint16_t, uint8_t>> &items, const std::vector<int> &def_of, uint16_t day) {
        Memory m;
        calendar(m, items, defs, def_of);
        m.put<uint32_t>(CAL + hc::CALENDAR_OWNER, own);
        hc::CalendarPick p = hc::pick_calendar({CAL, CAL + hc::TEAM_CALENDAR_SIZE, hc::TEAM_CALENDAR_SIZE, hc::CALENDAR_OWNER},
                                               &own, day, L, read, &m);
        std::vector<hc::Item> out;
        expect(p.at == CAL && hc::collect(p.at, day, L, read, &m, out), "a team calendar's items read");
        return out;
    };
    std::vector<hc::Item> items = today({{10, 1}, {12, 1}}, {0, 1}, 13);
    expect(!hc::breaks_before_weekend(items, false).breaks.empty(), "a season break over a race weekend is found on it");
    items = today({{10, 1}, {13, 0}}, {1, 2}, 13);
    hc::Weekend done{1, 10, hc::WEEKEND_COMPLETE, 4, 5, 5, "race", "", true};
    hc::OverlapFix f = hc::finished_overlap(items, false, done);
    expect(f.finished == 0 && f.next == 1, "and so is a finished weekend over the next one");
}

static void rounds_against_dates()
{
    auto left = [](uint32_t round, uint32_t rounds, uint32_t progress) {
        hc::Weekend w;
        w.round = round, w.rounds = rounds, w.progress = progress;
        return hc::rounds_left(w);
    };
    expect(left(1, 10, hc::WEEKEND_NOT_STARTED) == 10, "a career just started has every round left");
    expect(left(4, 10, hc::WEEKEND_IN_PROGRESS) == 6, "a weekend in progress is not a round left");
    expect(left(7, 10, hc::WEEKEND_COMPLETE) == 3, "after round 7 of 10 three are left");
    expect(left(10, 10, hc::WEEKEND_COMPLETE) == 0, "after the last race none is");
    expect(left(0, 0, 0) == 0 && left(3, 2, 0) == 0, "numbers that make no sense give none");

    hc::RaceDates d;
    hc::Weekend w{8, 10, hc::WEEKEND_NOT_STARTED, 0, 5, 0, "practice_1", "", false};
    std::string line = hc::race_dates_line(d, w, 314, 1, 0);
    expect(line.find("3 round(s) left (round 8/10, weekend not started), 0 race date(s) left from day 314") !=
                   std::string::npos &&
               line.find("calendar season 1, championship season 0 (they differ)") != std::string::npos,
           "rounds without dates and the two season counters: " + line);
    line = hc::race_dates_line(d, hc::Weekend{}, 314, 1, 1);
    expect(line.find("rounds left unknown") != std::string::npos, "a weekend that does not read leaves the rounds unknown");
}

static void contracts()
{
    hc::Contract c{0x01dc0000, 3, 2, 40, 12, 1};
    expect(hc::contract_line("Team HQ", c, 0x01dc0000, 1, 310) ==
               "[career] contract at Team HQ: team 0x01dc0000 (is the player's current team 0x01dc0000), state 12, active 1, "
               "signed on day 40 (today 310), end season 2, current season 1, length in seasons (unproven) 3, first season "
               "(unproven, end - length + 1) 0",
           "the contract line: " + hc::contract_line("Team HQ", c, 0x01dc0000, 1, 310));
    c.seasons = 5;
    std::string other = hc::contract_line("the contract decision", c, 0x00050000, 2, 400);
    expect(other.find("(not the player's current team 0x00050000)") != std::string::npos &&
               other.find("(unproven, end - length + 1) -2") != std::string::npos,
           "another team, and a length longer than the end season allows: " + other);
    expect(hc::contract_decision(0x5e3c3c2d) == "own team only" && hc::contract_decision(0xd2985448) == "choose a team" &&
               hc::contract_decision(0x7c9b1ec4) == "next, without a contracts component" &&
               hc::contract_decision(0x12) == "link 0x00000012",
           "the decision's words");
}

int main()
{
    contracts();
    race_dates_left();
    whose_calendar();
    two_human_drivers();
    fixes_on_a_team_calendar();
    rounds_against_dates();
    more_weekends_than_rounds();
    secret_meeting_on_p1();
    meeting_inserted_ahead();
    states_and_edges();
    unreadable();
    lines();
    session_watch();
    weekends();
    adds();
    season_break_over_weekend();
    season_break_left_alone();
    season_break_over_team_hq();
    dynamic_break_over_added_round();
    finished_weekend_over_next();
    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
