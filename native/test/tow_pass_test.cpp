// The host compiler may target FMA; every product here rounds on its own, as in the core's build of the pass.
#if defined(__clang__)
#pragma clang fp contract(off)
#elif defined(__GNUC__)
#pragma GCC optimize("fp-contract=off")
#endif

#include "core/guards/cars/tow_pass_logic.hpp"

#include <cmath>
#include <cstdio>
#include <limits>

namespace tp = runtime::tow_pass;

static int failures;
#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

static_assert(tp::STOCK_CARS * 32 * 4 <= 0xd00 && (tp::STOCK_CARS + 1) * 32 * 4 > 0xd00);
static_assert(tp::CARS == swofty_core::capacity::VEHICLES && tp::CARS > tp::STOCK_CARS);

static bool close_to(float a, float b, float tolerance) { return std::fabs(a - b) <= tolerance; }

// A racing car at (x, 0, z) driving along +x at speed, its wake axis along z, aero key `key`.
static tp::Car car(uint8_t id, float x, float z = 0, float speed = 1, float key = 10)
{
    tp::Car c;
    c.racing = c.may_tow = true;
    c.position[0] = x;
    c.position[2] = z;
    c.position[3] = 1;
    c.velocity[0] = speed;
    c.forward[0] = 1;
    c.axis[2] = 1;
    c.key = key;
    c.id = id;
    c.leader = 0xee;
    return c;
}

static void one_behind_another()
{
    tp::Car cars[2] = {car(7, 0), car(9, -1.01f)};
    cars[1].time = 0.25f;
    tp::Tow out[2];
    tp::solve(cars, 2, 0.5f, out);
    float ahead = (0.0f - (0.01f + -1.01f)) * 1.0f;
    float fall = 1.0f - ahead * tp::rcp(2.0f);
    CHECK(close_to(ahead, 1.0f, 1e-6f));
    CHECK(out[1].led && out[1].leader == 7);
    CHECK(out[1].factor == 1.0f - fall * fall);
    CHECK(close_to(out[1].factor, 0.75f, 1e-3f));
    CHECK(out[1].time == 0.75f);
    CHECK(close_to(out[1].gap, 1.01f, 1e-6f));
    CHECK(!out[0].led && out[0].leader == 0xee && out[0].factor == 1.0f && out[0].time == 0.0f && out[0].gap == 0.0f);
}

static void no_tow_without_a_car_ahead_in_reach()
{
    tp::Car cars[2] = {car(1, 0), car(2, -3.0f)};
    tp::Tow out[2];
    tp::solve(cars, 2, 0.5f, out);
    CHECK(!out[1].led && out[1].factor == 1.0f && out[1].time == 0.0f);

    tp::Car close[2] = {car(1, 0), car(2, -0.05f)};
    tp::solve(close, 2, 0.5f, out);
    CHECK(!out[1].led && out[1].factor == 1.0f);

    tp::Car still[2] = {car(1, 0, 0, 0), car(2, -1.01f)};
    tp::solve(still, 2, 0.5f, out);
    CHECK(!out[1].led);
}

static void gates()
{
    tp::Car cars[2] = {car(1, 0), car(2, -1.01f)};
    tp::Tow out[2];
    cars[1].may_tow = false;
    tp::solve(cars, 2, 0.5f, out);
    CHECK(!out[1].led && out[1].factor == 1.0f);
    cars[1].may_tow = true;
    cars[0].racing = false;
    tp::solve(cars, 2, 0.5f, out);
    CHECK(!out[1].led && out[1].factor == 1.0f);
    cars[0].racing = true;
    cars[1].racing = false;
    tp::solve(cars, 2, 0.5f, out);
    CHECK(!out[1].led);
    CHECK(tp::solve(cars, 1, 0.5f, out) == 0);
    CHECK(out[0].factor == 1.0f && !out[0].led);

    const float nan = std::numeric_limits<float>::quiet_NaN();
    CHECK(tp::may_tow(1, nan, 1.0f));
    CHECK(!tp::may_tow(0, nan, 1.0f));
    CHECK(tp::may_tow(0, 2.0f, 2.0f) && !tp::may_tow(0, 1.0f, 2.0f));
}

static void cone_width_follows_the_key()
{
    tp::Tow out[2];
    tp::Car wide[2] = {car(1, 0), car(2, -1.01f, 0.5f, 1, 10)};
    tp::solve(wide, 2, 0.5f, out);
    CHECK(out[1].led && out[1].factor > 0.75f && out[1].factor < 1.0f);

    tp::Car narrow[2] = {car(1, 0), car(2, -1.01f, 0.5f, 1, 0.05f)};
    tp::solve(narrow, 2, 0.5f, out);
    CHECK(!out[1].led && out[1].factor == 1.0f);

    tp::solve(wide, 2, 0.5f, out);
    float wide_factor = out[1].factor;
    tp::Car between[2] = {car(1, 0), car(2, -1.01f, 0.25f, 1, 4)};
    tp::solve(between, 2, 0.5f, out);
    CHECK(out[1].led && out[1].factor == wide_factor);
}

static void strongest_pull_leads()
{
    tp::Car cars[3] = {car(1, 0), car(2, -1.0f), car(3, -2.0f)};
    tp::Tow out[3];
    CHECK(tp::solve(cars, 3, 0.5f, out) == 3);
    CHECK(out[2].led && out[2].leader == 2);
    CHECK(close_to(out[2].gap, 1.0f, 1e-6f));
    float pull_far = 1.0f - (0.0f - (0.01f + -2.0f)) * tp::rcp(2.0f);
    pull_far *= pull_far;
    float pull_near = 1.0f - (-1.0f - (0.01f + -2.0f)) * tp::rcp(2.0f);
    pull_near *= pull_near;
    CHECK(out[2].factor == (1.0f - pull_near) * ((1.0f - pull_far) * 1.0f));
    CHECK(out[1].led && out[1].leader == 1);
}

// Sixty cars a metre apart: each is towed by the car ahead, with no car n and n + 32 sharing a slot as in the game's
// 32-bit mask, and the front car by none. The car two ahead (1.99 m along its velocity, its wake reaches 2 m) pulls too,
// barely, so every car from the third on has two pairs; with car 39 out, it pulls none and 40 and 41 lose one each.
static void sixty_cars()
{
    static tp::Car cars[60];
    static tp::Tow out[60];
    for (uint32_t i = 0; i < 60; i++)
        cars[i] = car(uint8_t(i), -float(i));
    CHECK(tp::solve(cars, 60, 0.5f, out) == 1 + 58 * 2);
    CHECK(!out[0].led && out[0].factor == 1.0f);
    for (uint32_t i = 1; i < 60; i++) {
        CHECK(out[i].led && out[i].leader == i - 1);
        CHECK(close_to(out[i].gap, 1.0f, 1e-5f));
        CHECK(out[i].time == 0.5f);
    }
    for (uint32_t i = 3; i < 60; i++)
        CHECK(close_to(out[i].factor, out[2].factor, 1e-4f));
    CHECK(out[1].factor > out[2].factor);

    cars[39].racing = false;
    CHECK(tp::solve(cars, 60, 0.5f, out) == 1 + 58 * 2 - 4);
    CHECK(out[40].led && out[40].leader == 38);
    CHECK(out[8].led && out[8].leader == 7);
}

static void comparison()
{
    tp::Tow a, b;
    CHECK(tp::differs(a, b) == 0);
    b.gap = std::numeric_limits<float>::quiet_NaN();
    a.gap = -std::numeric_limits<float>::quiet_NaN();
    CHECK(tp::differs(a, b) == 0);
    b.factor = 0.5f;
    b.leader = 3;
    CHECK(tp::differs(a, b) == (1u | 8u));
    a.time = -0.0f;
    CHECK(tp::differs(a, b) == (1u | 2u | 8u));
}

int main()
{
    one_behind_another();
    no_tow_without_a_car_ahead_in_reach();
    gates();
    cone_width_follows_the_key();
    strongest_pull_leads();
    sixty_cars();
    comparison();
    if (failures) {
        std::printf("tow_pass_test: %d failure(s)\n", failures);
        return 1;
    }
    std::printf("tow_pass_test: ok\n");
    return 0;
}
