// Host-native unit test for the core's race end probe (native/src/core/guards/session/race_end_probe_logic.hpp).
// Built and run by native/test/run_tests.sh race_end_probe.

#include "core/guards/session/race_end_probe_logic.hpp"

#include <cstdio>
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

    std::printf("%s\n", failed ? "FAILED" : "PASSED");
    return failed ? 1 : 0;
}
