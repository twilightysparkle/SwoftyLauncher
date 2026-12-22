// Host-native unit test for the core's race end probe (native/src/core/guards/session/race_end_probe_logic.hpp).
// Built and run by native/test/run_tests.sh race_end_probe.

#include "core/guards/session/race_end_probe_logic.hpp"

#include <cstdio>
#include <initializer_list>
#include <cstring>

namespace re = runtime::race_end_probe;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static void put32(uint8_t *e, size_t at, uint32_t v) { std::memcpy(e + at, &v, sizeof v); }
static void put64(uint8_t *e, size_t at, uint64_t v) { std::memcpy(e + at, &v, sizeof v); }

static void masked_float(uint8_t *e, size_t at, size_t mask_at, float value, uint32_t mask)
{
    uint32_t bits;
    std::memcpy(&bits, &value, sizeof bits);
    put32(e, at, bits ^ mask);
    put32(e, mask_at, mask);
}

static void masked_double(uint8_t *e, size_t at, size_t mask_at, double value, uint64_t mask)
{
    uint64_t bits;
    std::memcpy(&bits, &value, sizeof bits);
    put64(e, at, bits ^ mask);
    put64(e, mask_at, mask);
}

int main()
{
    uint8_t e[re::ENTRY_BYTES] = {};
    e[re::OFF_ID] = 7;
    e[re::OFF_STATUS] = 3;
    e[re::OFF_FINISH_FLAG] = 1;
    masked_float(e, re::OFF_PROGRESS, re::OFF_PROGRESS_MASK, 19.25f, 0xa5a5a5a5u);
    masked_double(e, re::OFF_TIME, re::OFF_TIME_MASK, 1812.5, 0x0123456789abcdefull);
    masked_double(e, re::OFF_PENALTY, re::OFF_PENALTY_MASK, 10.0, 0xfedcba9876543210ull);

    re::Row r = re::decode(e, 0);
    expect(r.id == 7 && r.status == 3 && r.finish_flag == 1, "id, status and finish flag are read as they are");
    expect(r.progress == 19.25f, "progress is unmasked");
    expect(r.race_time == 1812.5, "race time is unmasked");
    expect(r.penalty == 10.0, "penalty is unmasked");
    expect(re::total(r) == 1822.5, "mode 0 counts the penalty");
    r.sort_mode = 1;
    expect(re::total(r) == 1812.5, "another mode leaves the penalty out");

    expect(re::worth_noting(r), "a finished car is noted");
    r.status = 2;
    expect(re::worth_noting(r), "a car that took the flag is noted");
    r.finish_flag = 0;
    expect(!re::worth_noting(r), "a running car is not");

    re::Callers c;
    expect(c.note(0x1000), "a new caller is noted");
    expect(!c.note(0x1000), "the same caller is not noted twice");
    for (uint64_t i = 1; i < re::MAX_CALLERS; i++)
        c.note(0x2000 + i);
    expect(c.size() == re::MAX_CALLERS, "callers fill up to the limit");
    expect(!c.note(0x9999), "a caller past the limit is dropped");
    c.reset();
    expect(c.note(0x1000), "a reset starts over");

    re::Snapshot s;
    re::Row a, b;
    a.id = 9;
    a.race_time = 1.0;
    b.id = 2;
    s.note(a);
    s.note(b);
    a.race_time = 2.0;
    s.note(a);
    expect(s.size() == 2, "a car noted again replaces its row");
    s.sort_by_id();
    expect(s.at(0).id == 2 && s.at(1).id == 9 && s.at(1).race_time == 2.0, "rows list by vehicle");
    for (int i = 0; i < 100; i++) {
        re::Row x;
        x.id = uint8_t(i);
        s.note(x);
    }
    expect(s.size() == re::MAX_CARS, "the table keeps at most its size");

    re::Race race;
    expect(race.begin(1000), "the first call starts a race");
    expect(!race.begin(2000), "the next call is the same race");
    expect(!race.finished_seen(2000), "the dump is not due at the first finished car");
    expect(!race.due(2100), "not due inside the delay");
    expect(race.due(2000 + re::DUMP_AFTER_MS), "due after the delay");
    race.dumped();
    expect(!race.due(900000), "dumped once for the race");
    expect(!race.finished_seen(5000), "no second dump in the same race");
    expect(race.begin(5000 + re::NEW_RACE_AFTER_MS), "a long gap starts a new race");
    expect(!race.due(5000 + re::NEW_RACE_AFTER_MS), "the new race has nothing finished yet");
    race.finished_seen(400000);
    expect(race.due(400000 + re::DUMP_AFTER_MS), "the new race dumps again");

    uint8_t row[re::ENTRY_BYTES] = {};
    row[re::OFF_STATUS] = re::STATUS_RUNNING;
    row[re::OFF_REQUEST_STATUS] = re::STATUS_FINISHED;
    row[re::OFF_PENDING] = 1;
    expect(re::clamp_laps(19.0f, 18.0f, row) == 18.0f, "a finish with a lap too many is written with the race's laps");
    expect(re::clamp_laps(18.0f, 18.0f, row) == 18.0f && !re::over_race(18.0f, 18.0f), "a normal finish is left alone");
    expect(!re::over_race(18.0005f, 18.0f), "float noise inside the slack is left alone");
    expect(re::clamp_laps(6.0f, 18.0f, row) == 6.0f, "a finish below the bound is left alone");
    expect(re::clamp_laps(19.0f, 0.0f, row) == 19.0f, "no bound read leaves the progress alone");
    expect(re::clamp_laps(19.0f, 0.5f, row) == 19.0f && re::clamp_laps(19.0f, 400.0f, row) == 19.0f,
           "a bound that is not a lap count leaves the progress alone");
    uint8_t other[re::ENTRY_BYTES];
    std::memcpy(other, row, sizeof other);
    other[re::OFF_STATUS] = 3;
    expect(re::clamp_laps(19.0f, 18.0f, other) == 19.0f, "a car already finished is not rewritten");
    std::memcpy(other, row, sizeof other);
    other[re::OFF_REQUEST_STATUS] = 7;
    expect(re::clamp_laps(19.0f, 18.0f, other) == 19.0f, "a retirement is not rewritten");
    std::memcpy(other, row, sizeof other);
    other[re::OFF_PENDING] = 0;
    expect(re::clamp_laps(19.0f, 18.0f, other) == 19.0f, "a call with no request pending is not rewritten");
    expect(re::bound_from(18u ^ 0x5a5a5a5au, 0x5a5a5a5au) == 18.0f, "the bound is a u32 in two xored words");
    expect(re::bound_from(0, 0) == 0.0f && re::bound_from(201, 0) == 0.0f && re::bound_from(0x41900000u, 0) == 0.0f,
           "a bound that is not a lap count reads 0");
    for (uint32_t type : {0u, 1u, 2u, 3u, 4u})
        expect(re::session_bound(type, 5, 0) == 0.0f, "practice gives no bound");
    for (uint32_t type : {5u, 6u, 7u, 8u, 9u, 10u, 11u, 12u, 13u, 14u})
        expect(re::session_bound(type, 5, 0) == 0.0f, "qualifying and the sprint shootout give no bound");
    expect(re::session_bound(18, 1, 0) == 0.0f && re::session_bound(19, 5, 0) == 0.0f, "time trial gives no bound");
    expect(re::session_bound(15, 6, 0) == 6.0f, "a sprint or a race gives the bound");
    expect(re::session_bound(16, 18, 0) == 18.0f, "a sprint weekend's grand prix gives the bound");
    expect(re::session_bound(17, 18, 0) == 18.0f, "a third race gives the bound");
    re::Budget budget;
    unsigned taken = 0;
    for (int i = 0; i < 100; i++)
        taken += budget.take();
    expect(taken == re::MAX_OVER_LOGS, "the clamp lines are capped");
    budget.reset();
    expect(budget.take(), "a new race has a new budget");

    std::printf("%s\n", failed ? "FAILED" : "PASSED");
    return failed ? 1 : 0;
}
