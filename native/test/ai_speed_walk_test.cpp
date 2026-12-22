// Host-native unit test for the core's AI speed walk guard (native/src/core/guards/ai/ai_speed_walk_logic.hpp).
// Built and run by native/test/run_tests.sh ai_speed_walk.

#include "core/guards/ai/ai_speed_walk_logic.hpp"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <limits>

namespace sw = runtime::ai_speed_walk;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failed += !ok;
}

struct End {
    uint32_t segments = 0;
    float speed = 0;
    bool gave_up = false, ended = false;
};

template <class Gain> static End walk(float speed, float target, Gain gain, bool guarded = true)
{
    End e;
    sw::Walk w;
    for (uint32_t i = 0; i < 1000000; i++) {
        float next = gain(speed, i);
        speed = target > next ? next : target;
        e.segments = i + 1;
        e.speed = speed;
        if (guarded && sw::give_up(w, speed, target)) {
            e.gave_up = e.ended = true;
            return e;
        }
        if (!(target > speed)) {
            e.ended = true;
            return e;
        }
    }
    return e;
}

int main()
{
    auto accelerate = [](float a, float length, float top) {
        return [=](float v, uint32_t) { return std::min(top, std::sqrt(v * v + 2 * a * length)); };
    };
    auto dead = [](float, uint32_t) { return 1.9999661f; };

    expect(!walk(2.0f, 89.416275f, dead, false).ended, "without the guard the walk from the report's dump never ends");
    End e = walk(2.0f, 89.416275f, dead);
    expect(e.gave_up && e.segments == sw::STALLED_SEGMENTS + 1, "with it the walk ends 64 segments after the last gain");

    End game = walk(1.0f, 89.4f, accelerate(10, 5.86f, 100), false);
    e = walk(1.0f, 89.4f, accelerate(10, 5.86f, 100));
    expect(!e.gave_up && e.segments == game.segments && e.speed == game.speed, "a car that gets there walks as the game does");

    e = walk(1.0f, 95, accelerate(10, 5.86f, 90));
    expect(e.gave_up && e.speed == 90, "a car faster than its table's top speed ends at that top speed");

    e = walk(1.0f, 80, [](float v, uint32_t i) { return i % 60 == 59 ? v + 10 : v; });
    expect(!e.gave_up && e.speed == 80, "short runs with no gain do not end a walk that still gains");

    e = walk(1.0f, 80, [](float v, uint32_t) { return v + 0.001f; });
    expect(e.gave_up && e.segments == sw::MAX_SEGMENTS, "a walk that creeps ends at the segment cap");

    sw::Walk w;
    float nan = std::numeric_limits<float>::quiet_NaN();
    expect(!sw::give_up(w, nan, 80) && !sw::give_up(w, 80, nan) && !sw::give_up(w, 80, 80) && w.segments == 0,
           "a speed that is not a number, or is reached, is left to the game's test");

    return failed ? 1 : 0;
}
