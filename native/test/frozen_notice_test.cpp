// Host-native unit test for when the player is told that the game has frozen
// (native/src/core/diagnostics/frozen_notice_logic.hpp): a freeze that ends by itself says nothing, one that lasts is told
// until the game draws again, and an alt-tab, a debugger, a close or a stopped process is no freeze. Built and run by
// native/test/run_tests.sh frozen_notice.

#include "core/diagnostics/frozen_notice_logic.hpp"

#include <cstdio>

namespace fn = runtime::frozen_notice;
namespace sf = runtime::session_freeze;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

struct Game {
    fn::Judge j;
    sf::Look l;
    bool race = true;
    uint64_t told = 0;

    Game() { l.now = 1000; }

    void poll(uint64_t step = 1000)
    {
        l.now += step;
        told = j.poll(l, race);
    }

    void play(int seconds)
    {
        for (int i = 0; i < seconds; i++) {
            l.frame_at = l.now + 1000;
            poll();
        }
    }

    bool ever_told(int seconds)
    {
        bool any = false;
        for (int i = 0; i < seconds; i++) {
            poll();
            any |= told != 0;
        }
        return any;
    }
};

static void a_race()
{
    Game g;
    g.play(5);
    CHECK(!g.ever_told(29));
    g.poll();
    CHECK(g.told == fn::kRaceMs);
    g.poll();
    CHECK(g.told == fn::kRaceMs + 1000);
    g.play(1);
    CHECK(!g.told);
    CHECK(!g.ever_told(29));
}

static void a_load()
{
    Game g;
    g.race = false;
    g.play(5);
    CHECK(!g.ever_told(59));
    g.poll();
    CHECK(g.told == fn::kLoadMs);
    g.play(1);
    CHECK(!g.told);
}

static void before_the_first_frame()
{
    Game g;
    g.race = false;
    CHECK(!g.ever_told(300));
}

static void alt_tab()
{
    Game g;
    g.play(5);
    g.l.away = true;
    CHECK(!g.ever_told(120));
    g.l.away = false;
    CHECK(!g.ever_told(25));

    Game left;
    left.play(5);
    CHECK(!left.ever_told(10));
    left.l.away = true;
    CHECK(!left.ever_told(10));
    left.l.away = false;
    CHECK(!left.ever_told(9));
    CHECK(left.ever_told(1));
    left.l.away = true;
    left.poll();
    CHECK(left.told);
    left.l.away = false;
    left.poll();
    CHECK(left.told);
}

static void closing_and_debugger()
{
    Game g;
    g.play(5);
    CHECK(g.ever_told(31));
    g.l.closing = true;
    g.poll();
    CHECK(!g.told);

    Game d;
    d.play(5);
    d.l.debugger = true;
    CHECK(!d.ever_told(120));
}

static void stopped_process()
{
    Game g;
    g.play(5);
    g.poll(600000);
    CHECK(!g.told);
    CHECK(!g.ever_told(29));
    CHECK(g.ever_told(1));

    Game reporting;
    reporting.play(5);
    CHECK(!reporting.ever_told(14));
    reporting.l.now += 14000;
    reporting.j.busy(reporting.l.now);
    CHECK(!reporting.ever_told(1));
    CHECK(reporting.ever_told(1));
}

int main()
{
    a_race();
    a_load();
    before_the_first_frame();
    alt_tab();
    closing_and_debugger();
    stopped_process();
    std::printf(g_fail ? "%d check(s) failed\n" : "frozen notice: all checks passed\n", g_fail);
    return g_fail != 0;
}
