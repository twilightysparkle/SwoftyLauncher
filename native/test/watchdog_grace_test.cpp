// Host-native unit test for the core's boot watchdog grace (native/src/core/guards/engine/watchdog_grace_logic.hpp): which stalls
// the grace holds the game's watchdog kill for and which it lets through, against the stall shapes seen in the
// 1.6.11-1.7.2 hang reports. Built and run by native/test/run_tests.sh watchdog_grace.

#include "core/guards/engine/watchdog_grace_logic.hpp"

#include <cstdio>
#include <cstring>

namespace wg = runtime::watchdog_grace;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

int main()
{
    {
        wg::Flows f;
        CHECK(!f.allows(31000, 100000));
        CHECK(f.open(100000) == 0);
    }
    {
        wg::Flows f;
        f.flow(0xaa, 1, 50000, "StateFrontend");
        const wg::Entering *e = f.allows(31000, 90000);
        CHECK(e && e->hash == 0xaa && !std::strcmp(e->name, "StateFrontend"));
        CHECK(f.allows(wg::kCapMs, 90000));
        CHECK(!f.allows(wg::kCapMs + 1, 90000));
        f.flow(0xaa, 3, 120000, "StateFrontend");
        CHECK(!f.allows(31000, 121000));
        CHECK(f.open(121000) == 0);
    }
    {
        wg::Flows f;
        f.flow(1, 1, 1000, "A");
        f.flow(2, 1, 2000, "B");
        CHECK(f.open(3000) == 2);
        CHECK(!std::strcmp(f.allows(40000, 3000)->name, "B"));
        f.flow(2, 3, 4000, "B");
        CHECK(!std::strcmp(f.allows(40000, 5000)->name, "A"));
        f.flow(1, 3, 6000, "A");
        CHECK(!f.allows(40000, 7000));
    }
    {
        wg::Flows f;
        f.flow(7, 1, 1000, "Stale");
        CHECK(f.allows(40000, 1000 + wg::kEnteringMaxMs));
        CHECK(!f.allows(40000, 1000 + wg::kEnteringMaxMs + 1));
        CHECK(f.open(1000 + wg::kEnteringMaxMs + 1) == 0);
    }
    {
        wg::Flows f;
        f.flow(9, 1, 5000, "Again");
        f.flow(9, 1, 8000, "Again");
        CHECK(f.open(9000) == 1);
        CHECK(f.newest(9000)->since == 8000);
    }
    {
        wg::Flows f;
        for (uint32_t i = 0; i < wg::kSlots + 5; i++)
            f.flow(100 + i, 1, 1000 + i, "Many");
        CHECK(f.open(2000) == wg::kSlots);
        CHECK(f.newest(2000)->hash == 100 + wg::kSlots + 4);
        char longname[200];
        std::memset(longname, 'x', sizeof longname);
        longname[sizeof longname - 1] = 0;
        f.flow(1, 1, 5000, longname);
        CHECK(std::strlen(f.newest(5000)->name) == wg::kName - 1);
    }
    {
        wg::Flows f;
        f.flow(3, 1, 10000, "Back");
        CHECK(!f.newest(9000));
    }
    {
        wg::Flows f;
        wg::Judgement j = f.judge(31000, 100000);
        CHECK(j.verdict == wg::Verdict::NoFlow);
        f.flow(5, 1, 50000, "S");
        CHECK(f.judge(31000, 100000).verdict == wg::Verdict::Hold);
        CHECK(f.judge(31000, 100000).state == 1);
        j = f.judge(wg::kCapMs + 1, 100000);
        CHECK(j.verdict == wg::Verdict::CapReached);
        j = f.judge(wg::kMenuCapMs + 1, 50000 + wg::kEnteringMaxMs + 7);
        CHECK(j.verdict == wg::Verdict::TooOld && j.age == wg::kEnteringMaxMs + 7 && j.state == 1);
    }
    {
        wg::Flows f;
        f.flow(6, 1, 10000, "StateSession");
        f.flow(6, 2, 20000, "StateSession");
        CHECK(f.open(21000) == 1);
        wg::Judgement j = f.judge(35000, 55000);
        CHECK(j.verdict == wg::Verdict::Hold && j.state == 2 && j.age == 35000);
        CHECK(!std::strcmp(f.allows(35000, 55000)->name, "StateSession"));
        j = f.judge(35000, 20000 + wg::kUpdatingMaxMs + 1);
        CHECK(j.verdict == wg::Verdict::TooOld && j.state == 2);
        CHECK(!f.allows(35000, 20000 + wg::kUpdatingMaxMs + 1));
        f.flow(6, 3, 60000, "StateSession");
        CHECK(f.judge(35000, 61000).verdict == wg::Verdict::NoFlow);
    }
    {
        wg::Flows f;
        f.flow(1, 1, 1000, "Old");
        f.flow(2, 2, 900000, "Live");
        wg::Judgement j = f.judge(40000, 1000 + wg::kEnteringMaxMs + 5000);
        CHECK(j.verdict == wg::Verdict::Hold && j.state == 2);
        wg::Latest l = f.latest();
        CHECK(l.entering == 1000 && l.updating == 900000);
        CHECK(wg::judge(40000, 901000, l).verdict == wg::Verdict::Hold);
        CHECK(wg::judge(40000, 901000, wg::Latest{}).verdict == wg::Verdict::NoFlow);
        CHECK(!std::strcmp(wg::verdict_name(wg::Verdict::LockBusy), "flow table busy"));
    }
    {
        const uint64_t menu = 60000, nineMin = menu + 540000;
        wg::Flows f;
        f.flow(1, 2, menu, "StateFrontend");
        CHECK(f.judge(wg::kMenuCapMs + 1, nineMin).verdict == wg::Verdict::TooOld);
        f.load(nineMin);
        wg::Judgement j = f.judge(31000, nineMin + 31000);
        CHECK(j.verdict == wg::Verdict::Hold && j.state == 3 && j.age == 31000);
        CHECK(f.judge(wg::kCapMs, nineMin + wg::kCapMs).verdict == wg::Verdict::Hold);
        CHECK(f.judge(wg::kCapMs + 1, nineMin + wg::kCapMs + 1).verdict == wg::Verdict::CapReached);
        j = f.judge(wg::kMenuCapMs + 1, nineMin + wg::kLoadMaxMs + 1);
        CHECK(j.verdict == wg::Verdict::TooOld && j.state == 3);
        CHECK(f.latest().load == nineMin);
        CHECK(wg::judge(40000, nineMin + 1000, wg::Latest{0, 0, nineMin}).verdict == wg::Verdict::Hold);
    }
    {
        const uint64_t report = 1000000, silent = 30638, tick = report - silent;
        wg::Flows f;
        f.flow(0xe1, 2, report - 913200, "#e11edb87");
        f.flow(0x7c, 1, report - 454200, "#7c8bb060");
        f.flow(0x55, 2, report - 333500, "StateSession");
        f.flow(0x8a, 2, report - 333500, "#8ad771dc");
        f.flow(0xba, 2, report - 236900, "#ba16bc16");
        f.flow(0x03, 2, report - 236900, "#03d0c539");
        f.screen("pause", report - 81900);
        wg::Judgement j = f.judge(silent, report);
        CHECK(j.verdict == wg::Verdict::Hold && j.cap == wg::kRunningCapMs);
        CHECK(f.judge(wg::kRunningCapMs, tick + wg::kRunningCapMs).verdict == wg::Verdict::Hold);
        j = f.judge(wg::kRunningCapMs + 1, tick + wg::kRunningCapMs + 1);
        CHECK(j.verdict == wg::Verdict::Running && j.age == 236900 - silent);
        CHECK(wg::judge(60660, tick + 60660, f.latest()).verdict == wg::Verdict::Running);
        CHECK(!std::strcmp(wg::verdict_name(j.verdict), "session running"));
    }
    {
        auto session = [](wg::Flows &f) {
            f.flow(1, 1, 1000, "StateLoadSession");
            f.flow(1, 2, 1100, "StateLoadSession");
            f.flow(2, 1, 9000, "StateSession");
            f.flow(2, 2, 10000, "StateSession");
        };
        auto held = [](const wg::Flows &f, uint64_t tick) {
            const wg::Judgement j = f.judge(120000, tick + 120000);
            return j.verdict == wg::Verdict::Hold && j.cap == wg::kCapMs;
        };
        wg::Flows f;
        session(f);
        CHECK(held(f, 100000));
        f.flow(1, 0, 11000, "StateLoadSession");
        CHECK(held(f, 11000 + wg::kRunningFramesMs - 1));
        CHECK(!held(f, 11000 + wg::kRunningFramesMs));
        f.flow(3, 1, 90000, "#podium");
        CHECK(held(f, 90000 + 5000));
        CHECK(!held(f, 90000 + wg::kRunningFramesMs));
        f.load(150000);
        CHECK(held(f, 150000 + 5000));
        f.screen("loading_transitions", 200000);
        CHECK(held(f, 250000));
        f.screen("hud", 260000);
        CHECK(held(f, 260000 + 5000));
        CHECK(!held(f, 260000 + wg::kRunningFramesMs));
        f.flow(2, 3, 300000, "StateSession");
        f.flow(4, 1, 300000, "StateUnloadSession");
        f.flow(4, 2, 300100, "StateUnloadSession");
        CHECK(held(f, 350000));
    }
    {
        wg::Flows f;
        f.flow(1, 2, 1000, "StateTeamHQ");
        f.flow(2, 2, 50000, "StateTeamHQToSession");
        CHECK(f.latest().running == 0);
        CHECK(f.judge(120000, 50000 + 120000).verdict == wg::Verdict::Hold);
        CHECK(f.judge(wg::kCapMs, 50000 + wg::kCapMs).verdict == wg::Verdict::Hold);
    }
    {
        const uint64_t signal = 1000000, silent = 30039, tick = signal - silent;
        wg::Flows f;
        f.flow(0x55, 2, signal - 108200, "StateSession");
        f.flow(0x03, 2, signal - 62600, "#03d0c539");
        CHECK(f.judge(120000, tick + 120000).verdict == wg::Verdict::Running);
        f.screen("pause", signal - 2400);
        CHECK(f.judge(120000, tick + 120000).verdict == wg::Verdict::Hold);
        f.screen("hud", tick + wg::kScreenAfterTickMs);
        CHECK(f.judge(120000, tick + 120000).verdict == wg::Verdict::Running);
    }
    {
        const uint64_t signal = 1000000, silent = 30201, tick = signal - silent, newest = signal - 350859;
        wg::Flows f;
        f.flow(0xe1, 2, newest - 114100, "#e11edb87");
        f.flow(0x29, 2, newest - 71900, "#290b11ae");
        f.flow(0x95, 2, newest - 9300, "#957880c6");
        f.flow(0x5e, 2, newest, "#5e31bae3");
        f.screen("settings_container", tick - 26200);
        wg::Judgement j = f.judge(silent, signal);
        CHECK(j.verdict == wg::Verdict::Hold && j.cap == wg::kMenuCapMs && j.state == 2 && j.age == 350859);
        CHECK(f.named(j) && !std::strcmp(f.named(j)->name, "#5e31bae3"));
        CHECK(wg::judge(silent, signal, f.latest()).verdict == wg::Verdict::Hold);
        CHECK(f.judge(wg::kMenuCapMs, tick + wg::kMenuCapMs).verdict == wg::Verdict::Hold);
        bool ended = false;
        for (uint32_t s = 30001; s <= wg::kMenuCapMs + 1000 && !ended; s += 1000)
            ended = f.judge(s, tick + s).verdict != wg::Verdict::Hold;
        CHECK(ended);
        j = f.judge(wg::kMenuCapMs + 1, tick + wg::kMenuCapMs + 1);
        CHECK(j.verdict == wg::Verdict::TooOld && j.cap == wg::kCapMs);
        CHECK(f.judge(wg::kCapMs + 1, tick + wg::kCapMs + 1).verdict == wg::Verdict::CapReached);

        f.flow(0x55, 2, newest, "StateSession");
        CHECK(f.latest().session);
        CHECK(f.judge(silent, signal).verdict == wg::Verdict::TooOld);
        CHECK(f.judge(wg::kRunningCapMs + 1, tick + wg::kRunningCapMs + 1).verdict == wg::Verdict::Running);
        f.screen("loading_transitions", tick - 1000);
        CHECK(f.judge(silent, signal).verdict == wg::Verdict::TooOld);
        f.flow(0x55, 0, newest, "StateSession");
        CHECK(!f.latest().session);
        CHECK(f.judge(silent, signal).verdict == wg::Verdict::Hold);
    }
    CHECK(wg::bucket(0) == 0 && wg::bucket(29999) == 0 && wg::bucket(30000) == 1 && wg::bucket(179999) == 5);
    if (g_fail) {
        std::printf("watchdog grace test: %d failure(s)\n", g_fail);
        return 1;
    }
    std::printf("watchdog grace test OK\n");
    return 0;
}
