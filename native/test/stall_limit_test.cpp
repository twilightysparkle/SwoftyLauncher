// Host unit test for core/diagnostics/crash/stall_limit_logic.hpp and core/diagnostics/window_watch_logic.hpp: the
// load-stall report resumes every thread it suspends exactly once, also while its own read hangs, and the game
// window's changes are logged once each. native/test/run_tests.sh stall_limit builds and runs it.
#include "core/diagnostics/crash/stall_limit_logic.hpp"
#include "core/diagnostics/window_watch_logic.hpp"

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <thread>

namespace sl = runtime::stall_limit;
namespace ww = runtime::window_watch;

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

int main()
{
    hold();
    race();
    limits();
    window();
    if (failed) {
        std::printf("%d check(s) failed\n", failed);
        return 1;
    }
    std::printf("stall limit: all checks passed\n");
    return 0;
}
