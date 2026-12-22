// Host-native unit test for the cutscene asset wait log (native/src/core/diagnostics/cutscene_wait_logic.hpp): when a
// wait is reported, and the lines. Built and run by native/test/run_tests.sh cutscene_wait.

#include "core/diagnostics/cutscene_wait_logic.hpp"

#include <cstdio>
#include <string>

namespace cw = runtime::cutscene_wait;

static int failures = 0;

#define CHECK(x)                                                                                                                 \
    do {                                                                                                                         \
        if (!(x)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #x);                                                              \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

// Polls `batch` every second from `from` to `to`, not loaded; how many times a report was due.
static int poll_for(cw::Tracker &t, uintptr_t batch, uint64_t from, uint64_t to)
{
    int due = 0;
    for (uint64_t now = from; now <= to; now += 1000)
        due += t.poll(batch, false, now);
    return due;
}

int main()
{
    {
        cw::Tracker t;
        CHECK(poll_for(t, 1, 1000, 60000) == 0);
        CHECK(t.poll(1, false, 61000));
        CHECK(poll_for(t, 1, 62000, 200000) == 0);
    }
    {
        cw::Tracker t;
        CHECK(poll_for(t, 1, 1000, 59000) == 0);
        CHECK(!t.poll(1, true, 60000));
        CHECK(poll_for(t, 1, 61000, 120000) == 0);
        CHECK(poll_for(t, 1, 121000, 121000) == 1);
    }
    {
        cw::Tracker t;
        CHECK(poll_for(t, 1, 1000, 50000) == 0);
        CHECK(poll_for(t, 1, 50000 + cw::kGapMs, 100000) == 0);
    }
    {
        cw::Tracker t;
        int due = 0;
        for (uintptr_t batch = 1; batch <= 6; batch++)
            due += poll_for(t, batch, batch * 100000, batch * 100000 + 61000);
        CHECK(due == cw::kReports);
    }

    CHECK(cw::archive_of("/data/asset_groups/a/b.assetgroup") == "2025_asset_groups/a/b.erp");
    CHECK(cw::archive_of("asset_groups/a.assetgroup") == "2025_asset_groups/a.erp");
    CHECK(cw::archive_of("x0123456789abcdef").empty());
    CHECK(cw::archive_of("asset_groups/a.erp").empty());

    cw::State s;
    CHECK(cw::state_text(s) == "not tracked (never asked for, or already dropped)");
    s.tracked = true;
    s.loading = 1;
    s.references = 2;
    s.request = 1;
    CHECK(cw::state_text(s) == "loading, 2 reference(s), load request state 1 (not finished)");
    CHECK(cw::group_line(0, "", "") == "[cutscene-wait]   1: (unreadable)");
    CHECK(cw::group_line(1, "p", "a.b") == "[cutscene-wait]   2: p (archive redirected to add-on a.b)");

    if (failures) {
        std::printf("%d check(s) failed\n", failures);
        return 1;
    }
    std::printf("cutscene wait: all checks passed\n");
    return 0;
}
