// Host-native unit test for the unload unstick decision (native/src/core/diagnostics/unload_unstick_logic.hpp): the four
// Steam hang dumps (a primary world task and two extraWorld_track_layer_25 tasks, the second busy, no world left in the
// module) must be unstuck, and a busy task whose module still has a world, a lone busy task, two different names, a busy
// primary, an unread list and a short wait must not. Built and run by native/test/run_tests.sh unload_unstick.

#include "core/diagnostics/unload_unstick_logic.hpp"

#include <cstdio>
#include <cstring>

namespace sl = runtime::session_loader;
namespace uu = runtime::unload_unstick;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

static void task(sl::WorldTask &t, size_t index, uint32_t kind, uint8_t busy, const char *name, size_t active, size_t stopping)
{
    t = sl::WorldTask{};
    t.read = true;
    t.index = index;
    t.object = 0x2a4b8f70 + index * 0xd0;
    t.world_task = true;
    t.fields_read = true;
    t.busy = busy;
    t.stop_flag = 1;
    t.kind = kind;
    t.module = 0x84a2e870;
    t.name_read = true;
    std::snprintf(t.name, sizeof t.name, "%s", name);
    t.module_read = true;
    t.active.read = true;
    t.active.total = active;
    t.active.got = active;
    t.stopping.read = true;
    t.stopping.total = stopping;
    t.stopping.got = stopping;
}

static sl::WorldSet dump(const char *track)
{
    sl::WorldSet s;
    s.read = true;
    s.total = s.got = 3;
    task(s.task[0], 0, 0, 0, track, 0, 0);
    task(s.task[1], 1, 1, 0, "extraWorld_track_layer_25", 0, 0);
    task(s.task[2], 2, 1, 1, "extraWorld_track_layer_25", 0, 0);
    return s;
}

static void steam_dumps()
{
    const char *tracks[4] = {"melbourne", "melbourne", "montreal", "montreal"};
    const uint64_t waits[4] = {60400, 180900, 60300, 180000};
    for (int i = 0; i < 4; i++) {
        sl::WorldSet s = dump(tracks[i]);
        uu::Verdict v = uu::decide(s, waits[i]);
        CHECK(v.act && v.count == 1 && !v.clear[0] && !v.clear[1] && v.clear[2]);
    }
    sl::WorldSet s = dump("montreal");
    char text[640];
    uu::line(s.task[2], 10300, text, sizeof text);
    CHECK(std::strstr(text, "[unload] the session unload has waited 10 s") && std::strstr(text, "\"extraWorld_track_layer_25\""));
    CHECK(std::strstr(text, "cleared that busy byte"));
}

static void no_unstick()
{
    sl::WorldSet s = dump("montreal");
    CHECK(!uu::decide(s, 9999).act && uu::decide(s, 10000).act);

    s = dump("montreal");
    s.task[2].active.total = s.task[2].active.got = 1;
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    s.task[2].stopping.total = s.task[2].stopping.got = 1;
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    s.task[1].busy = 1;
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    s.total = s.got = 2;
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    std::snprintf(s.task[2].name, sizeof s.task[2].name, "extraWorld_track_layer_24");
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    s.task[0].busy = 1;
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    s.task[2].active.read = false;
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    s.task[2].name_read = false;
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    s.got = 2;
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    s.read = false;
    CHECK(!uu::decide(s, 60000).act);

    s = dump("montreal");
    s.task[1].world_task = false;
    CHECK(!uu::decide(s, 60000).act);

    sl::WorldSet lone;
    lone.read = true;
    lone.total = lone.got = 1;
    task(lone.task[0], 0, 1, 1, "extraWorld_track_layer_25", 0, 0);
    CHECK(!uu::decide(lone, 60000).act);

    sl::WorldSet healthy;
    healthy.read = true;
    healthy.total = healthy.got = 2;
    task(healthy.task[0], 0, 0, 0, "montreal", 0, 0);
    task(healthy.task[1], 1, 1, 0, "extraWorld_track_layer_25", 0, 0);
    CHECK(!uu::decide(healthy, 60000).act);
}

int main()
{
    steam_dumps();
    no_unstick();
    if (g_fail) {
        std::printf("unload_unstick: %d failure(s)\n", g_fail);
        return 1;
    }
    std::printf("unload_unstick: ok\n");
    return 0;
}
