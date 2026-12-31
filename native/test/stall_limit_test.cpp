// Host unit test for core/diagnostics/crash/stall_limit_logic.hpp, core/diagnostics/window_watch_logic.hpp and
// core/diagnostics/start_watch_logic.hpp: the load-stall report resumes every thread it suspends exactly once, also
// while its own read hangs, the game window's changes are logged once each, and a window that stops answering during
// the start is logged a few times at most. native/test/run_tests.sh stall_limit builds and runs it.
#include "core/diagnostics/crash/stall_limit_logic.hpp"
#include "core/diagnostics/start_watch_logic.hpp"
#include "core/diagnostics/window_watch_logic.hpp"

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <thread>

namespace sl = runtime::stall_limit;
namespace ww = runtime::window_watch;
namespace sw = runtime::start_watch;

static int failed = 0;
static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static std::atomic<int> suspended[2];
static void resume(int thread) { suspended[thread]--; }
using Hold = sl::Hold<int, void (*)(int)>;

static void hold()
{
    auto yield = [] { std::this_thread::yield(); };
    Hold h(resume);
    h.expire(1000000);
    expect(suspended[0] == 0, "the guard resumes nothing while no thread is held");
    suspended[0]++;
    h.take(0, 1000);
    h.expire(1000 + sl::kHoldMs - 1);
    expect(suspended[0] == 1 && !h.early(), "a thread held for less than the limit stays held");
    expect(h.let_go(yield) && suspended[0] == 0, "the reader resumes it");
    h.expire(100000);
    expect(suspended[0] == 0, "the guard does not resume it again");
    suspended[1]++;
    h.take(1, 2000);
    h.expire(2000 + sl::kHoldMs);
    expect(suspended[1] == 0 && h.early(), "the guard resumes a thread held too long");
    expect(!h.let_go(yield) && suspended[1] == 0, "the reader learns that and does not resume it again");
    suspended[0]++;
    h.take(0, 3000);
    expect(!h.early() && h.let_go(yield) && suspended[0] == 0, "the next thread starts afresh");
}

static void race()
{
    Hold h(resume);
    std::atomic<bool> stop{false};
    std::thread guard([&] {
        while (!stop)
            h.expire(sl::kHoldMs * 2);
    });
    int kept = 0, wrong = 0;
    for (int i = 0; i < 200000; i++) {
        suspended[0]++;
        h.take(0, sl::kHoldMs);
        kept += h.let_go([] { std::this_thread::yield(); });
        wrong += suspended[0] != 0;
    }
    stop = true;
    guard.join();
    std::printf("      %d of 200000 resumed by the reader\n", kept);
    expect(!wrong, "reader and guard at once resume each thread exactly once");
}

static void limits()
{
    expect(!sl::over(5000, 5000 + sl::kTotalMs - 1) && sl::over(5000, 5000 + sl::kTotalMs), "the reading ends after its limit");
    expect(sl::kTotalMs + sl::kHoldMs < 5000, "a report holds the game up for under five seconds");
}

static void window()
{
    ww::Watch w;
    char line[256];
    ww::Look l{true, false, false, 0, 0, 2560, 1440};
    expect(w.line(l, line, sizeof line) && !std::strcmp(line, "[window] the game window is in front, 2560x1440 at 0,0, "
                                                              "without a frame"),
           "the first look is logged");
    expect(!w.line(l, line, sizeof line), "no change, no line");
    l.front = false;
    expect(w.line(l, line, sizeof line) && std::strstr(line, "is now behind another window"), "a lost focus is logged");
    ww::Look small{false, true, true, -32000, -32000, 160, 28};
    expect(w.line(small, line, sizeof line) && std::strstr(line, "minimised, 2560x1440 at 0,0"),
           "a minimised window keeps its last size");
    expect(!w.line(small, line, sizeof line), "and is logged once");
    l.front = true;
    l.width = 1920, l.height = 1080;
    expect(w.line(l, line, sizeof line) && std::strstr(line, "1920x1080"), "a new size is logged");
    int lines = 0;
    for (int i = 0; i < 1000; i++) {
        l.front = !l.front;
        lines += w.line(l, line, sizeof line) != 0;
    }
    expect(lines == ww::kMaxLines - 4, "a window that keeps changing runs out of lines");
}

static void start()
{
    char line[320];
    auto has = [&](const char *text) { return std::strstr(line, text) != nullptr; };
    {
        sw::Watch w;
        expect(!w.line({1000, false, true}, line, sizeof line), "no window, no line");
        expect(!w.line({2000, true, false}, line, sizeof line), "a window that answers has no line");
        expect(w.line({8000, true, true, true, sw::Place::present, 5200}, line, sizeof line) && has("silent for about 5.0 s") &&
                   has("in front") && has("in the game's Present for 5.2 s"),
               "a window that stopped is logged at once, with its thread's place");
        expect(!w.line({9000, true, true}, line, sizeof line), "not every second");
        expect(w.line({13000, true, true, false, sw::Place::paint, 700}, line, sizeof line) && has("behind another window") &&
                   has("in the overlay's paint for 0.7 s"),
               "again after 5 s");
        expect(!w.line({22000, true, true}, line, sizeof line) && w.line({23000, true, true}, line, sizeof line) &&
                   has("not in Present or the overlay's paint"),
               "then after 10 s");
        expect(w.line({24000, true, false}, line, sizeof line) && has("answers again after 21.0 s, behind another window"),
               "and once when it answers again");
        expect(!w.line({25000, true, false}, line, sizeof line), "which is logged once");
    }
    {
        sw::Watch w;
        sw::Look l{40000, true, true};
        l.after = "logo total, 2.0 s before";
        expect(w.line(l, line, sizeof line) && has("; the last step done, on any thread: logo total, 2.0 s before"),
               "a silence says what was done last");
        l.now = 41000, l.hung = false;
        expect(w.line(l, line, sizeof line) && has("answers again after 6.0 s") &&
                   has("the last step done, on any thread: logo total"),
               "and counts the five seconds Windows waits before saying so");
    }
    {
        sw::Watch w;
        int lines = 0;
        uint64_t now = 1000;
        for (int i = 0; i < 100; i++) {
            lines += w.line({now += 1000, true, true}, line, sizeof line) != 0;
            lines += w.line({now += 1000, true, false}, line, sizeof line) != 0;
        }
        expect(lines == sw::kMaxLines && has("does not respond"), "a start has a few lines, the last for a silent window");
    }
    {
        sw::Watch w;
        int lines = 0;
        uint64_t now = 1000;
        sw::Look l;
        l.window = true;
        l.presented = false;
        for (int i = 0; i < 10; i++) {
            l.now = now += 250, l.hung = true, l.front = false;
            lines += w.line(l, line, sizeof line) != 0;
            expect(has("does not respond") && has("before the first Present"), "a silence before the first Present");
            l.now = now += 1500, l.hung = false, l.front = true;
            lines += w.line(l, line, sizeof line) != 0;
            expect(has("in front, before the first Present"), "its end says where the window is");
        }
        expect(lines == 20 && has("answers again after 6.5 s"), "every change before the first Present is logged");
        l.presented = true;
        l.now = now += 250, l.hung = true;
        expect(w.line(l, line, sizeof line) && !has("before the first Present"), "and none of them counts after it");
    }
    {
        sw::Watch w;
        expect(!w.tell(1000), "nothing to tell before a look");
        w.line({2000, true, false}, line, sizeof line);
        expect(!w.tell(2000), "a window that answers is not told");
        w.line({3000, true, true}, line, sizeof line);
        expect(w.tell(3000) && w.tell(3000 + sw::kTellMs - 1), "a silent window is told");
        expect(!w.tell(3000 + sw::kTellMs), "not for longer than a minute");
        w.line({4000, true, false}, line, sizeof line);
        expect(!w.tell(4000), "nor once it answers");
        w.line({5000, true, true}, line, sizeof line);
        w.finish(true, 5000, line, sizeof line);
        w.finish(true, 5000 + sw::kRunOnMs, line, sizeof line);
        expect(!w.tell(5000), "nor after the start");
    }
    {
        sw::Watch w;
        expect(!w.finish(true, 8000, line, sizeof line), "a watch with no silence ends without a line");
        expect(w.over() && !w.line({9000, true, true}, line, sizeof line), "nothing after the start");
        expect(sw::start_over("fe_home") && !sw::start_over("splash"), "the main menu ends the start, the title does not");
    }
    {
        expect(!sw::watch_due(false, 0, 100000), "no menu and no session, the watch goes on");
        expect(!sw::watch_due(false, 90000, 90000 + sw::kAfterMenuMs - 1), "a fresh menu is watched after a long title");
        expect(sw::watch_due(false, 90000, 90000 + sw::kAfterMenuMs), "until it has been up for 30 s");
        expect(sw::watch_due(true, 0, 1000), "a session ends it at once");
    }
    {
        sw::Watch w;
        w.line({1000, true, true}, line, sizeof line);
        expect(!w.finish(true, 2000, line, sizeof line) && !w.over(), "an open silence keeps a due watch going");
        expect(w.line({9000, true, false}, line, sizeof line) && has("answers again"), "so its end is logged");
        expect(!w.finish(true, 9000, line, sizeof line) && w.over(), "and the watch ends with it");
    }
    {
        sw::Watch w;
        w.line({1000, true, true}, line, sizeof line);
        w.finish(true, 2000, line, sizeof line);
        expect(!w.finish(true, 2000 + sw::kRunOnMs - 1, line, sizeof line) && !w.over(), "not past the limit");
        expect(w.finish(true, 2000 + sw::kRunOnMs, line, sizeof line) && has("still silent after 62.0 s") && w.over(),
               "which it says when it stops");
    }
    {
        sw::Watch w;
        uint64_t now = 1000;
        for (int i = 0; i < 10; i++) {
            w.line({now += 1000, true, true}, line, sizeof line);
            w.line({now += 1000, true, false}, line, sizeof line);
        }
        expect(w.finish(true, now, line, sizeof line) && has("answers again, said as the watch stops"),
               "an answer the line limit left out is said at the end");
    }
}

int main()
{
    hold();
    race();
    limits();
    window();
    start();
    if (failed) {
        std::printf("%d check(s) failed\n", failed);
        return 1;
    }
    std::printf("stall limit: all checks passed\n");
    return 0;
}
