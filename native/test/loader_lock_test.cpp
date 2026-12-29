// Host-native unit test for the core's loader lock watch (native/src/core/diagnostics/loader_lock_watch_logic.hpp): a
// thread that keeps the loader lock is reported once, and a slow boot, a loader at work, a busy holder, a debugger, a
// close or a stopped process is not. Built and run by native/test/run_tests.sh loader_lock.

#include "core/diagnostics/loader_lock_watch_logic.hpp"

#include <cstdio>

namespace ll = runtime::loader_lock;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

struct Game {
    ll::Watch w;
    ll::Look l;
    int reports = 0, released = 0;
    ll::Due last;

    Game()
    {
        l.now = 1000;
        l.started = true;
        l.cpu_ms = 100;
        l.cpu_read = true;
        run(1000);
    }

    // cpu is the holder's CPU per thousand of a core.
    void run(uint64_t ms, uint64_t cpu = 0, bool loading = false)
    {
        for (uint64_t at = 0; at < ms; at += ll::kPollMs) {
            l.now += ll::kPollMs;
            l.cpu_ms += ll::kPollMs * cpu / 1000;
            if (loading && l.now % 3000 == 0)
                l.modules++;
            ll::Due d = w.poll(l);
            if (d.report) {
                reports++;
                last = d;
            }
            released += d.released;
        }
    }
};

static void stuck_holder()
{
    Game g;
    g.l.owner = 1696;
    g.l.modules = 200;
    g.run(ll::kHeldMs);
    CHECK(g.reports == 0);
    g.run(ll::kPollMs);
    CHECK(g.reports == 1);
    CHECK(g.last.owner == 1696 && g.last.index == 1 && g.last.held_ms >= ll::kHeldMs);
    g.run(600000);
    CHECK(g.reports == 1);
    g.l.owner = 0;
    g.run(ll::kPollMs);
    CHECK(g.released == 1);
}

static void not_without_a_break()
{
    Game free_between;
    for (int i = 0; i < 100; i++) {
        free_between.l.owner = 5;
        free_between.run(4000);
        free_between.l.owner = 0;
        free_between.run(ll::kPollMs);
    }
    CHECK(free_between.reports == 0 && free_between.released == 0);

    Game others;
    for (int i = 0; i < 100; i++) {
        others.l.owner = 5 + i % 2;
        others.run(4000);
    }
    CHECK(others.reports == 0);
}

static void slow_boot()
{
    Game boot;
    boot.l.started = false;
    boot.l.owner = 7;
    boot.run(ll::kStartHeldMs);
    CHECK(boot.reports == 0);
    boot.run(ll::kPollMs);
    CHECK(boot.reports == 1);

    Game loading;
    loading.l.owner = 7;
    loading.l.modules = 100;
    loading.run(120000, 0, true);
    CHECK(loading.reports == 0);

    Game unpacking;
    unpacking.l.owner = 7;
    unpacking.run(ll::kBusyHeldMs, 500);
    CHECK(unpacking.reports == 0);
    unpacking.run(ll::kPollMs, 500);
    CHECK(unpacking.reports == 1);
}

static void stopped_or_closing()
{
    Game asleep;
    asleep.l.owner = 9;
    asleep.run(4000);
    asleep.l.now += 3600000;
    asleep.run(4000);
    CHECK(asleep.reports == 0);
    asleep.run(2000);
    CHECK(asleep.reports == 1);

    Game closing;
    closing.l.owner = 9;
    closing.l.quiet = true;
    closing.run(60000);
    CHECK(closing.reports == 0);
}

static void a_close_or_debugger_after_the_report()
{
    Game g;
    g.l.owner = 9;
    g.run(10000);
    CHECK(g.reports == 1);
    g.l.quiet = true;
    g.run(10000);
    g.l.quiet = false;
    g.run(60000);
    CHECK(g.reports == 1 && g.released == 0);
    g.l.owner = 0;
    g.run(ll::kPollMs);
    CHECK(g.released == 1);

    g.l.owner = 9;
    g.run(10000);
    CHECK(g.reports == 2);
    g.l.quiet = true;
    g.l.owner = 0;
    g.run(ll::kPollMs);
    CHECK(g.released == 2);
}

static void a_new_thread_at_work()
{
    Game g;
    g.l.owner = 7;
    g.l.cpu_ms = 0;
    g.run(ll::kPollMs);
    g.run(ll::kBusyHeldMs - ll::kPollMs, 500);
    CHECK(g.reports == 0);

    Game unread;
    unread.l.cpu_read = false;
    unread.l.owner = 7;
    unread.run(ll::kHeldMs + ll::kPollMs, 500);
    CHECK(unread.reports == 1 && unread.last.cpu_ms == 0);
}

static void at_most_three()
{
    Game g;
    for (uint32_t i = 0; i < 6; i++) {
        g.l.owner = 100 + i;
        g.run(10000);
    }
    CHECK(g.reports == ll::kMaxReports);
}

int main()
{
    stuck_holder();
    not_without_a_break();
    slow_boot();
    stopped_or_closing();
    a_close_or_debugger_after_the_report();
    a_new_thread_at_work();
    at_most_three();
    if (g_fail)
        std::printf("%d check(s) failed\n", g_fail);
    return g_fail ? 1 : 0;
}
