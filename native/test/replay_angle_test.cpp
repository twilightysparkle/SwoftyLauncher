#include "core/guards/session/replay_angle_logic.hpp"

#include <cstdio>
#include <cstring>
#include <limits>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace ra = runtime::replay_angle;

static bool zeroed(float angle) { return ra::repair(angle) && angle == 0.0f; }

static bool untouched(float angle)
{
    float after = angle;
    return !ra::repair(after) && !std::memcmp(&after, &angle, sizeof angle);
}

int main()
{
    CHECK(zeroed(-9.15e37f), "-9.15e37 is set to 0");
    CHECK(zeroed(9.15e37f), "9.15e37 is set to 0");
    CHECK(zeroed(std::numeric_limits<float>::quiet_NaN()), "NaN is set to 0");
    CHECK(zeroed(std::numeric_limits<float>::infinity()), "infinity is set to 0");
    CHECK(zeroed(-std::numeric_limits<float>::infinity()), "negative infinity is set to 0");
    for (float angle : {0.0f, -0.0f, 1.5f, -6.2831855f, 6.2831855f, 25.132742f, -25.0f, 80.0f, ra::LIMIT, -ra::LIMIT, 1.0e-40f})
        CHECK(untouched(angle), "a normal angle is left bit for bit");

    ra::Tally tally;
    uint32_t logged = 0;
    for (int i = 0; i < 100; i++)
        logged += tally.note();
    CHECK(logged == ra::LINES, "only the first repairs are logged");
    CHECK(tally.repaired.load() == 100, "every repair is counted");
    CHECK(ra::line(7, 3, "replayed drawn", -9.15e37f) ==
              "[replay] wheel angle: car 7 wheel 3: the replayed drawn spin angle was -9.15e+37; set to 0",
          "the line names the car, the wheel and the value");
    return failures ? 1 : 0;
}
