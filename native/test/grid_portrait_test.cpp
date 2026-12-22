// Host-native unit test for the grid portrait timeout's decisions (core/guards/session/grid_portrait_logic.hpp): when it
// is due, when it is not, once per load, and the list left after none, one or several ids are taken out. Built and run
// by native/test/run_tests.sh grid_portrait.

#include "core/guards/session/grid_portrait_logic.hpp"

#include <cstdio>
#include <initializer_list>

namespace gp = runtime::grid_portraits;
namespace sl = runtime::session_loader;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

static sl::LoadWait load(std::initializer_list<uint32_t> states)
{
    sl::LoadWait w{};
    w.read = true;
    w.state = 1;
    w.cutscene = w.g24 = w.subtasks = w.g0c = w.g14 = w.g18 = w.assets = 2;
    w.g10c = w.spawn_made = 1;
    w.grid.read = true;
    uint32_t id = 1;
    for (uint32_t state : states) {
        sl::IdState &e = w.grid.id[w.grid.shown];
        e.id = id++;
        e.where = sl::Found;
        e.state = state;
        w.grid.shown = w.grid.got = ++w.grid.total;
        if (!e.ready())
            w.grid.waiting = true;
    }
    return w;
}

static bool run(gp::Watch &s, const sl::LoadWait &w, uint64_t from, uint64_t to, uint64_t &at)
{
    for (uint64_t now = from; now <= to; now += gp::kPollMs) {
        uint64_t waited = 0;
        if (gp::due(s, w, now, waited)) {
            at = now;
            return true;
        }
    }
    return false;
}

static void due_after_the_wait_and_once()
{
    gp::Watch s;
    uint64_t at = 0;
    sl::LoadWait w = load({2, 1, 2});
    CHECK(run(s, w, 1000, 100000, at));
    CHECK(at == 1000 + gp::kWaitMs);
    CHECK(!run(s, w, at, at + 100000, at));
    gp::follow(s, 1, 2);
    CHECK(run(s, w, 200000, 300000, at));
}

static void not_due()
{
    uint64_t at = 0;
    gp::Watch s;
    CHECK(!run(s, load({2, 2}), 1000, 100000, at));
    CHECK(!run(s, load({}), 1000, 100000, at));
    auto breaks = [&](auto change) {
        gp::Watch fresh;
        sl::LoadWait w = load({2, 1});
        change(w);
        CHECK(!run(fresh, w, 1000, 100000, at));
    };
    breaks([](sl::LoadWait &w) { w.read = false; });
    breaks([](sl::LoadWait &w) { w.state = 7; });
    breaks([](sl::LoadWait &w) { w.cutscene = 1; });
    breaks([](sl::LoadWait &w) { w.g24 = 0; });
    breaks([](sl::LoadWait &w) { w.subtasks = 1; });
    breaks([](sl::LoadWait &w) { w.spawn_made = 0; });
    breaks([](sl::LoadWait &w) { w.assets = 1; });
    breaks([](sl::LoadWait &w) { w.g10c = 0; });
    breaks([](sl::LoadWait &w) { w.g110 = 1; });
    breaks([](sl::LoadWait &w) { w.g114 = 1; });
    breaks([](sl::LoadWait &w) { w.thumbs_done = 1; });
    breaks([](sl::LoadWait &w) { w.grid.unknown = 1; });
    breaks([](sl::LoadWait &w) { w.grid.total = 70; });
}

static void the_clock_restarts()
{
    gp::Watch s;
    uint64_t at = 0;
    CHECK(!run(s, load({1, 1}), 1000, 21000, at));
    CHECK(run(s, load({2, 1}), 21500, 100000, at));
    CHECK(at == 21500 + gp::kWaitMs);

    gp::Watch t;
    sl::LoadWait other = load({2, 1});
    other.assets = 1;
    CHECK(!run(t, load({2, 1}), 1000, 21000, at));
    CHECK(!run(t, other, 21500, 22000, at));
    CHECK(run(t, load({2, 1}), 22500, 100000, at));
    CHECK(at == 22500 + gp::kWaitMs);

    gp::Watch u;
    CHECK(!run(u, load({2, 1}), 1000, 21000, at));
    CHECK(run(u, load({2, 1}), 60000, 200000, at));
    CHECK(at == 60000 + gp::kWaitMs);
}

static void the_list_left()
{
    sl::LoadWait w = load({2, 1, 2, 0});
    uint32_t keep[sl::kShownIds];
    bool drop[sl::kShownIds] = {};
    CHECK(gp::compact(w.grid, drop, keep) == 4 && keep[0] == 1 && keep[3] == 4);
    drop[1] = true;
    CHECK(gp::compact(w.grid, drop, keep) == 3 && keep[0] == 1 && keep[1] == 3 && keep[2] == 4);
    drop[3] = true;
    CHECK(gp::compact(w.grid, drop, keep) == 2 && keep[0] == 1 && keep[1] == 3);
    drop[0] = drop[2] = true;
    CHECK(gp::compact(w.grid, drop, keep) == 0);
}

int main()
{
    due_after_the_wait_and_once();
    not_due();
    the_clock_restarts();
    the_list_left();
    if (g_fail)
        std::printf("grid portraits: %d failure(s)\n", g_fail);
    else
        std::printf("grid portraits: ok\n");
    return g_fail ? 1 : 0;
}
