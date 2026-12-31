// Host-native unit test for the race-never-started watch and the loading screen view tracker
// (native/src/core/diagnostics/race_watch_logic.hpp), replayed from a session that loaded, built its HUD and then showed
// nothing for ten minutes (session 20261230-215234). Built and run by native/test/run_tests.sh race_watch.

#include "core/diagnostics/race_watch_logic.hpp"

#include <cstdio>
#include <cstring>
#include <memory>

namespace rw = runtime::race_watch;
using frontend::view_flow::djb2;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

static void flow(rw::Watch &w, const char *name, uint32_t to) { w.flow(djb2(name), to, name); }

static std::unique_ptr<rw::Watch> race()
{
    auto w = std::make_unique<rw::Watch>();
    flow(*w, "StateLoadSession", 1);
    flow(*w, "StateLoadSession", 0);
    flow(*w, "StateSession", 1);
    flow(*w, "StateSession", 2);
    w->screen("hud", 1000);
    return w;
}

// The live state off: completed laps are all that shows a running race.
static rw::Look plain(uint64_t now)
{
    rw::Look l;
    l.now = now;
    l.race = true;
    l.laps_read = true;
    return l;
}

// Two cars read and standing still.
static rw::Look grid(uint64_t now)
{
    rw::Look l = plain(now);
    for (int i = 0; i < 2; i++) {
        l.cars[i].present = l.cars[i].has_speed = l.cars[i].has_pit = true;
        l.cars[i].lap = 1;
    }
    return l;
}

// Whether the watch reports within twenty minutes of looks like `make`'s from `from`.
template <class F> static bool reports(rw::Watch &w, F make, uint64_t from = 2000)
{
    for (uint64_t t = from; t < from + 1200000; t += 1000)
        if (w.poll(make(t)))
            return true;
    return false;
}

int main()
{
    for (auto make : {plain, grid}) {
        auto w = race();
        CHECK(!w->poll(make(2000)));
        CHECK(!w->poll(make(2000 + rw::kStillMs - 1)));
        CHECK(w->poll(make(2000 + rw::kStillMs)));
        CHECK(w->still_ms(2000 + rw::kStillMs) == rw::kStillMs);
        CHECK(!reports(*w, make, 2000 + rw::kStillMs + 1000)); // once per load
        flow(*w, "StateLoadSession", 1);                       // the next load starts over
        CHECK(!reports(*w, make));
        flow(*w, "StateSession", 2);
        w->screen("hud", 1000);
        CHECK(reports(*w, make));
    }
    { // no HUD, no session, not a race, no way to see a running one
        rw::Watch bare;
        flow(bare, "StateSession", 2);
        CHECK(!reports(bare, grid));
        auto left = race();
        flow(*left, "StateSession", 3);
        CHECK(!reports(*left, grid));
        auto other = race();
        CHECK(!reports(*other, [](uint64_t t) {
            rw::Look l = grid(t);
            l.race = false;
            return l;
        }));
        auto blind = race();
        CHECK(!reports(*blind, [](uint64_t t) {
            rw::Look l = plain(t);
            l.laps_read = false;
            return l;
        }));
    }
    { // the states that must not count, and the time starting over after one
        void (*const off[])(rw::Look &) = {[](rw::Look &l) { l.room = true; }, [](rw::Look &l) { l.away = true; },
                                           [](rw::Look &l) { l.red_flag = 1; }};
        for (auto set : off) {
            auto w = race();
            CHECK(!reports(*w, [set](uint64_t t) {
                rw::Look l = grid(t);
                set(l);
                return l;
            }));
            const uint64_t t = 2000000;
            CHECK(!w->poll(grid(t)));
            CHECK(!w->poll(grid(t + rw::kStillMs - 1)));
            CHECK(w->poll(grid(t + rw::kStillMs)));
        }
        for (const char *lap : {"FormationLap", "CinFormationLap"}) {
            auto w = race();
            flow(*w, lap, 2);
            CHECK(!reports(*w, grid));
            flow(*w, lap, 0);
            CHECK(reports(*w, grid, 2000000));
        }
    }
    { // anything moving: the race got going, for good
        void (*const moved[])(rw::Look &) = {[](rw::Look &l) { l.cars[1].speed = rw::kMovingSpeed + 1; },
                                             [](rw::Look &l) { l.cars[1].speed = -20; },
                                             [](rw::Look &l) { l.cars[1].lap = 2; },
                                             [](rw::Look &l) { l.cars[0].pit_status = 1; },
                                             [](rw::Look &l) { l.cars[0].pit_state = 2; },
                                             [](rw::Look &l) { l.cars[0].pit_stops = 1; },
                                             [](rw::Look &l) { l.safety_car = 1; },
                                             [](rw::Look &l) { l.yellow_sectors = 1; },
                                             [](rw::Look &l) { l.chequered = 1; }};
        for (auto set : moved) {
            auto w = race();
            CHECK(!w->poll(grid(2000)));
            rw::Look l = grid(3000);
            set(l);
            CHECK(!w->poll(l));
            CHECK(!reports(*w, grid, 4000));
        }
        auto w = race();
        CHECK(!w->poll(plain(2000)));
        w->lap();
        CHECK(!reports(*w, plain, 3000));
        auto early = std::make_unique<rw::Watch>(); // a lap message before the HUD is the load's
        flow(*early, "StateSession", 2);
        early->lap();
        early->screen("hud", 1000);
        CHECK(reports(*early, plain));
        auto unread = race(); // a value that starts being read is no change
        rw::Look first = grid(2000);
        first.cars[0].lap = -1;
        first.cars[0].has_pit = false;
        CHECK(!unread->poll(first));
        CHECK(reports(*unread, grid, 3000));
    }
    { // the screens line
        auto w = race();
        w->screen("pause_menu", 4000);
        char text[512];
        w->screens_line(text, sizeof text, 10000);
        CHECK(!std::strcmp(text, "screens opened, newest first: \"pause_menu\" 6 s ago, \"hud\" 9 s ago"));
    }
    { // a view model switched off by the close is not one that finished
        char line[160];
        rw::off_text(line, sizeof line, "loading screen", 34200, false);
        CHECK(!std::strcmp(line, "[screen] loading screen off after 34.2 s"));
        rw::off_text(line, sizeof line, "loading screen", 34200, true);
        CHECK(!std::strcmp(line, "[screen] loading screen still on after 34.2 s when the game was closed"));
    }
    { // loading screen view models
        rw::OpenViews v;
        char text[128];
        CHECK(v.line("loading screen", text, sizeof text, 0) == 0 && !text[0]);
        uint64_t ms = 0;
        CHECK(!v.off(1, 500, ms));
        CHECK(v.on(1, 1000) && !v.on(1, 2000) && v.on(2, 3000));
        v.line("loading screen", text, sizeof text, 61000);
        CHECK(!std::strcmp(text, "loading screen switched on 59 s ago, no off seen\n"));
        CHECK(v.off(1, 62000, ms) && ms == 60000); // timed from the repeated on
        v.line("loading screen", text, sizeof text, 63000);
        CHECK(!std::strcmp(text, "loading screen switched on 60 s ago, no off seen\n"));
        CHECK(v.off(2, 64000, ms) && ms == 61000);
        v.line("loading screen", text, sizeof text, 70000);
        CHECK(!std::strcmp(text, "loading screen closed 6 s ago\n"));
        char tiny[8];
        CHECK(v.line("loading screen", tiny, sizeof tiny, 70000) == 7);
    }
    if (g_fail) {
        std::printf("%d failure(s)\n", g_fail);
        return 1;
    }
    std::printf("race_watch: all checks passed\n");
    return 0;
}
