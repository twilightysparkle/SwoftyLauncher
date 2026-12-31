// Host-native unit test for when the player is told that the game has frozen
// (native/src/core/diagnostics/frozen_notice_logic.hpp): a freeze that ends by itself says nothing, one that lasts is told
// until the game draws again, and an alt-tab, a debugger, a close or a stopped process is no freeze. Built and run by
// native/test/run_tests.sh frozen_notice. The stacks and the fault are those of players' reports.

#include "core/diagnostics/driver_freeze_logic.hpp"
#include "core/diagnostics/frozen_notice_logic.hpp"

#include <cstdio>

namespace fn = runtime::frozen_notice;
namespace sf = runtime::session_freeze;
namespace df = runtime::driver_freeze;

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

static void game_filters()
{
    // stall-20261231-111936: the render thread, innermost frame first.
    const char *const stuck[] = {"ntdll.dll",      "KERNELBASE.dll", "nvwgf2umx.dll",   "d3d11.dll", "NvCamera64.dll",
                                 "NvCamera64.dll", "nvwgf2umx.dll",  "swofty_core.dll", "F1_25.exe"};
    CHECK(df::camera_stuck(stuck, 9, 30000));
    CHECK(!df::camera_stuck(stuck, 9, df::kStuckPresentMs - 1));
    const char *const without[] = {"ntdll.dll", "nvwgf2umx.dll", nullptr, "dxgi.dll", "F1_25.exe"};
    CHECK(!df::camera_stuck(without, 5, 30000));

    CHECK(fn::cause(30000, 0, 9000, 8000) == fn::Cause::camera);
    CHECK(fn::cause(30000, 0, 7000, 8000) == fn::Cause::unknown);
    CHECK(fn::cause(30000, 0, 0, 0) == fn::Cause::unknown);
    CHECK(fn::cause(0, 60000, 9000, 8000) == fn::Cause::driver);
    CHECK(fn::cause(30000, 60000, 0, 8000) == fn::Cause::driver);
}

static void driver_signs()
{
    CHECK(df::driver_module("nvwgf2umx.dll+0x47c1b3"));
    CHECK(df::driver_module("NVWGF2UMX.DLL+0x1"));
    CHECK(df::driver_module("amdxc64.dll+0x10"));
    CHECK(!df::driver_module("NvCamera64.dll+0x710a3"));
    CHECK(!df::driver_module("sl.dlss_g.dll+0x10"));
    CHECK(!df::driver_module("D3D12Core.dll+0x10"));
    CHECK(!df::driver_module(nullptr));

    df::Signs s;
    s.fault(0, nullptr, 500);
    CHECK(!s.fault_at.load());
    s.fault(0x1000, "F1_25.exe+0x1000", 1000);
    CHECK(!s.fault_at.load());
    s.fault(0x7ff47c1b3, "nvwgf2umx.dll+0x47c1b3", 16000);
    CHECK(s.fault_at.load() == 16000);
    s.fault(0x1000, nullptr, 17000);
    CHECK(s.fault_at.load() == 16000);
    s.fault(0x7ff47c1b3, nullptr, 18000);
    CHECK(s.fault_at.load() == 18000);
}

struct Picture {
    fn::DriverJudge j;
    fn::Screen s;
    uint64_t told = 0;

    Picture()
    {
        s.now = 1000;
        s.presents = 1;
        poll();
    }

    void poll(uint64_t step = 1000)
    {
        s.now += step;
        told = j.poll(s);
    }

    void present(int seconds)
    {
        for (int i = 0; i < seconds; i++) {
            s.presents += 60;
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

static void driver_failed()
{
    Picture g;
    g.present(16);
    g.s.fault_at = g.s.now;
    CHECK(!g.ever_told(59));
    g.poll();
    CHECK(g.told == fn::kDriverMs);
    g.s.away = true;
    g.poll();
    CHECK(g.told);
    g.present(1);
    CHECK(!g.told);

    Picture survived;
    survived.present(16);
    survived.s.fault_at = survived.s.now;
    survived.present(120);
    CHECK(!survived.told);
    CHECK(!survived.ever_told(300));

    Picture healthy;
    healthy.present(16);
    CHECK(!healthy.ever_told(300));

    Picture never;
    never.s.presents = 0;
    never.s.fault_at = 1000;
    CHECK(!never.ever_told(300));
}

static void driver_failed_but_quiet()
{
    Picture loading;
    loading.present(16);
    loading.s.fault_at = loading.s.now;
    loading.s.loading = true;
    CHECK(!loading.ever_told(300));
    loading.s.loading = false;
    CHECK(!loading.ever_told(59));
    CHECK(loading.ever_told(1));
    loading.s.loading = true;
    loading.poll();
    CHECK(!loading.told);

    Picture minimised;
    minimised.present(16);
    minimised.s.fault_at = minimised.s.now;
    minimised.s.away = true;
    CHECK(!minimised.ever_told(300));

    Picture closing;
    closing.present(16);
    closing.s.fault_at = closing.s.now;
    closing.s.closing = true;
    CHECK(!closing.ever_told(300));

    Picture stopped;
    stopped.present(16);
    stopped.s.fault_at = stopped.s.now;
    stopped.poll(600000);
    CHECK(!stopped.told);
    CHECK(!stopped.ever_told(59));
    CHECK(stopped.ever_told(1));
}

int main()
{
    a_race();
    a_load();
    before_the_first_frame();
    alt_tab();
    closing_and_debugger();
    stopped_process();
    game_filters();
    driver_signs();
    driver_failed();
    driver_failed_but_quiet();
    std::printf(g_fail ? "%d check(s) failed\n" : "frozen notice: all checks passed\n", g_fail);
    return g_fail != 0;
}
