// Host-native unit test for the cutscene asset wait log (native/src/core/diagnostics/cutscene_wait_logic.hpp): when a
// wait is reported, and the lines. Built and run by native/test/run_tests.sh cutscene_wait.

#include "core/diagnostics/cutscene_wait_logic.hpp"

#include <cstdio>
#include <cstring>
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

static void scenes()
{
    struct SceneObject {
        const void *const *vtable;
    };
    const void *table[8] = {};
    table[cw::kSceneNameSlot / 8] = reinterpret_cast<const void *>(uintptr_t(0x1234));
    SceneObject a{table}, b{nullptr};
    uint64_t queue[4] = {uint64_t(reinterpret_cast<uintptr_t>(&a)), 0, uint64_t(reinterpret_cast<uintptr_t>(&b)), 0};
    uint8_t manager[0x90] = {};
    uint64_t begin = uint64_t(reinterpret_cast<uintptr_t>(queue)), end = begin + sizeof queue;
    std::memcpy(manager + cw::kScenesBegin, &begin, 8);
    std::memcpy(manager + cw::kScenesEnd, &end, 8);
    auto read = [](uint64_t at, void *out, size_t n) {
        if (at < 0x10000)
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(uintptr_t(at)), n);
        return true;
    };
    static cw::Scenes s;
    cw::read_scenes(read, uint64_t(reinterpret_cast<uintptr_t>(manager)), s);
    CHECK(s.read && s.total == 2 && s.got == 2);
    CHECK(s.scene[0].read && s.scene[0].getter == 0x1234);
    CHECK(!s.scene[1].read);
    CHECK(cw::preparing_head(1, s) ==
          "[cutscene-wait] the cutscene manager has been preparing scenes for 60 s (mode 1). 2 scene(s) queued:");
    CHECK(cw::scene_line(0, s.scene[0], "grid_reveal", 0) == "[cutscene-wait]   scene 1: grid_reveal");
    CHECK(cw::scene_line(1, s.scene[1], "", 0) == "[cutscene-wait]   scene 2: not readable");
    CHECK(cw::scene_line(0, s.scene[0], "", 0).find("name not readable, vtable 0x") != std::string::npos);
    const char raw[] = "ab\x01z";
    CHECK(cw::scene_name(read, uint64_t(reinterpret_cast<uintptr_t>(raw))) == "ab?z");

    cw::read_scenes(read, 0, s);
    CHECK(!s.read && cw::preparing_head(0, s).find("not readable") != std::string::npos);
}

int main()
{
    {
        cw::Tracker t;
        poll_for(t, 0x1000, 0, cw::kNameMs - 1000);
        CHECK(!t.wants_name(0x1000, cw::kNameMs - 1000));
        poll_for(t, 0x1000, cw::kNameMs - 1000, cw::kNameMs);
        CHECK(t.wants_name(0x1000, cw::kNameMs));
        CHECK(!t.wants_name(0x1000, cw::kNameMs));
        t.name(0x1000, 5, "asset_groups/a\x01.assetgroup");
        size_t seen = 0;
        t.waiting(cw::kNameMs, [&](const cw::Waited &w) {
            seen++;
            char line[768];
            CHECK(cw::waited_line(line, sizeof line, w, cw::State{}, cw::kNameMs) > 0);
            CHECK(std::strstr(line, "waited on for 10 s"));
            CHECK(std::strstr(line, "asset_groups/a?.assetgroup (5 group(s))"));
        });
        CHECK(seen == 1);
        t.poll(0x1000, true, cw::kNameMs);
        t.waiting(cw::kNameMs, [&](const cw::Waited &) { seen++; });
        CHECK(seen == 1);
        // Four sets a run are named; a later one is listed without its names.
        for (uintptr_t set = 1; set <= size_t(cw::kReports); set++) {
            poll_for(t, set * 0x2000, 20000, 20000 + cw::kNameMs);
            CHECK(t.wants_name(set * 0x2000, 20000 + cw::kNameMs) == (set < size_t(cw::kReports)));
        }
    }
    scenes();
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
