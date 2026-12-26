#include "core/telemetry/session_clock.hpp"

#include <algorithm>
#include <cmath>
#include <cstdio>

static int failures;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                                   \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

// The sum as it was, in the feed's own float.
struct FloatClock {
    float seconds = 0;
    float add(double dt) { return seconds += float(dt); }
};

// How far the clock ever is from the real time in ten hours, looked at after every frame.
template <class Clock> static double worst(int fps)
{
    constexpr int SECONDS = 10 * 3600;
    Clock clock;
    double off = 0;
    for (int frame = 1; frame <= SECONDS * fps; frame++)
        off = std::max(off, std::fabs(double(clock.add(1.0 / fps)) - double(frame) / fps));
    return off;
}

int main()
{
    constexpr double ALLOWED = 0.1;
    for (int fps : {60, 72, 89, 144, 240}) {
        const double now = worst<runtime::telemetry::SessionClock>(fps), before = worst<FloatClock>(fps);
        printf("%d fps for ten hours: off by up to %.4f s, by %.1f s when summed in a float\n", fps, now, before);
        CHECK(now < ALLOWED);
        CHECK(!(before < ALLOWED));
    }
    runtime::telemetry::SessionClock clock;
    clock.add(20000);
    clock.reset();
    CHECK(clock.add(0) == 0);
    CHECK(clock.add(0.5) == 0.5f);
    if (!failures)
        printf("session clock: all checks passed\n");
    return failures != 0;
}
