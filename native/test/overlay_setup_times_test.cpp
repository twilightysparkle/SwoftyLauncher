// Host-native unit test for the overlay renderer's setup line (native/src/core/hud/overlay/setup_times.hpp): when it is
// written, what it holds, a failed setup and a small buffer. Built and run by native/test/run_tests.sh overlay_setup_times.

#include "core/hud/overlay/setup_times.hpp"

#include <cstdio>
#include <cstring>
#include <string>

using hud::overlay::SetupTimes;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

static std::string text(const SetupTimes &t, bool ok)
{
    char b[512] = {};
    return t.text(b, sizeof b, ok) ? b : "";
}

static void test_slow_setup()
{
    SetupTimes t;
    t.compiler = SetupTimes::loaded_now;
    t.add(SetupTimes::library, 2000.5);
    t.add(SetupTimes::vs, 1000);
    t.add(SetupTimes::ps, 400);
    t.add(SetupTimes::cvs, 50);
    t.add(SetupTimes::cps, 300);
    t.add(SetupTimes::roots, 1.5);
    t.add(SetupTimes::pipeline, 547.5);
    t.add(SetupTimes::buffers, 0.5);
    CHECK(text(t, true) == "[overlay] renderer setup took 4300 ms: shader compiler dll 2000.5 (loaded now), shaders VS 1000.0, "
                           "PS 400.0, CVS 50.0, CPS 300.0, root signatures 1.5, pipeline 547.5, lists and buffers 0.5");
    t.compiler = SetupTimes::already_loaded;
    CHECK(text(t, true).find("shader compiler dll 2000.5 (already loaded)") != std::string::npos);
}

static void test_shipped_shaders()
{
    SetupTimes t;
    t.add(SetupTimes::roots, 1);
    t.add(SetupTimes::pipeline, 199);
    CHECK(text(t, true).find("took 200 ms: shader compiler dll 0.0 (not used), shaders VS 0.0,") != std::string::npos);
}

static void test_threshold()
{
    SetupTimes t;
    CHECK(text(t, true).empty());
    t.add(SetupTimes::vs, 60);
    t.add(SetupTimes::pipeline, 39.5);
    CHECK(text(t, true).empty());
    CHECK(text(t, false).empty());
    t.add(SetupTimes::buffers, 0.5);
    CHECK(text(t, true).find("took 100 ms: ") != std::string::npos);
}

static void test_failed_setup()
{
    SetupTimes t;
    t.add(SetupTimes::library, 150);
    CHECK(text(t, false).find("took 150 ms, failed at shader compiler dll: ") != std::string::npos);
    t.add(SetupTimes::vs, 10);
    t.add(SetupTimes::ps, 10);
    CHECK(text(t, false).find("took 170 ms, failed at PS: ") != std::string::npos);
    t.add(SetupTimes::buffers, 10);
    CHECK(text(t, false).find("failed at lists and buffers: ") != std::string::npos);
    CHECK(text(t, true).find("failed") == std::string::npos);
}

static void test_clock()
{
    SetupTimes t;
    t.done(SetupTimes::library);
    double first = t.total();
    t.done(SetupTimes::vs);
    CHECK(first >= 0 && t.total() >= first);
}

static void test_small_buffer()
{
    SetupTimes t;
    t.add(SetupTimes::pipeline, 500);
    char b[24];
    std::memset(b, '#', sizeof b);
    CHECK(t.text(b, 20, true));
    CHECK(std::strlen(b) == 19 && b[20] == '#');
}

int main()
{
    test_slow_setup();
    test_shipped_shaders();
    test_threshold();
    test_failed_setup();
    test_clock();
    test_small_buffer();
    if (g_fail) {
        std::printf("overlay_setup_times: %d failure(s)\n", g_fail);
        return 1;
    }
    std::printf("overlay_setup_times: ok\n");
    return 0;
}
