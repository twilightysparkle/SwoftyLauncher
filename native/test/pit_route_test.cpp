#include "core/guards/session/pit_route_logic.hpp"

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <vector>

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

namespace pr = runtime::pit_route;

constexpr float LAP = 1784.938232421875f;

static bool near(float a, float b) { return std::fabs(a - b) < 0.01f; }
static uint64_t at(const void *p) { return reinterpret_cast<uint64_t>(p); }
static float total(const pr::Route &r) { return r.to_entry + r.pit_lane + r.from_exit; }

static pr::Route measured(float start, float entry, float lane, float exit, float end)
{
    pr::Route r;
    r.to_entry = entry - start;
    r.pit_lane = lane;
    r.from_exit = end - exit;
    r.pit_lane_offset = -r.to_entry;
    r.from_exit_offset = exit - (r.to_entry + lane);
    return r;
}

static float track_at(const pr::Route &r, float distance)
{
    float d = std::fmod(distance + r.from_exit_offset, LAP);
    return d < 0 ? d + LAP : d;
}

int main()
{
    pr::Route r = measured(1674.224853515625f, 30.25415f, 469.1411437988281f, 460.8684f, 601.8746337890625f);
    CHECK(near(total(r), -1033.8234f), "the crash's track gives the route the game measured, a negative one");
    CHECK(pr::wrap(r, LAP, true), "its way to the pit entry crosses the finish line");
    CHECK(near(r.to_entry, 140.9675f) && near(r.from_exit, 141.0062f), "so it is as long as the way from the pit exit");
    CHECK(near(total(r), 751.1148f), "and the route is a sum of three real lengths");
    CHECK(near(r.pit_lane_offset, -r.to_entry), "the pit lane starts where the way to it ends");
    CHECK(near(track_at(r, r.to_entry + r.pit_lane), 460.8684f) && near(track_at(r, total(r)), 601.8746f),
          "the track after the pit lane still runs from the pit exit to the route's end");
    CHECK(!pr::wrap(r, LAP, true), "a route that was put right is not changed again");

    pr::Route after = measured(1000, 1140, 500, 1700, 1700 + 141 - LAP);
    CHECK(after.from_exit < 0 && pr::wrap(after, LAP, true), "the finish line can lie after the pit exit too");
    CHECK(near(after.from_exit, 141) && near(after.to_entry, 140) && near(after.pit_lane_offset, -140) &&
              near(track_at(after, 140 + 500), 1700),
          "then only the last part changes");

    pr::Route plain = measured(1000, 1140, 400, 1560, 1700);
    CHECK(!pr::wrap(plain, LAP, true) && near(plain.to_entry, 140) && near(plain.from_exit, 140),
          "a route without the finish line is left alone");
    pr::Route open = measured(1674, 30, 469, 460, 601);
    CHECK(!pr::wrap(open, LAP, false) && open.to_entry < 0, "a track that is no loop has no lap to add");
    CHECK(!pr::wrap(open, 0, true) && !pr::wrap(open, NAN, true) && !pr::wrap(open, 100, true),
          "nor has one whose length makes no sense");

    std::vector<uint8_t> performance(0x100), spline(0x90);
    const uint64_t p = at(performance.data()), s = at(spline.data());
    pr::Route game = measured(1674.224853515625f, 30.25415f, 469.1411437988281f, 460.8684f, 601.8746337890625f), before;
    float last = game.from_exit_offset;
    CHECK(!pr::fix(p, last, before), "a session without a track is left alone");
    std::memcpy(performance.data() + pr::TRACK_SPLINE, &s, sizeof s);
    spline[pr::SPLINE_CLOSED] = 1;
    pr::store(p + pr::LAP_LENGTH, LAP);
    pr::store(p + pr::TO_ENTRY_LENGTH, game.to_entry);
    pr::store(p + pr::PIT_LANE_LENGTH, game.pit_lane);
    pr::store(p + pr::PIT_LANE_OFFSET, game.pit_lane_offset);
    pr::store(p + pr::FROM_EXIT_LENGTH, game.from_exit);
    CHECK(pr::fix(p, last, before) && near(before.to_entry, -1643.9707f), "the game's own fields are read");
    CHECK(near(pr::load<float>(p + pr::TO_ENTRY_LENGTH), 140.9675f) &&
              near(pr::load<float>(p + pr::PIT_LANE_OFFSET), -140.9675f) &&
              near(pr::load<float>(p + pr::PIT_LANE_LENGTH), 469.1411f) &&
              near(pr::load<float>(p + pr::FROM_EXIT_LENGTH), 141.0062f) && near(last, game.from_exit_offset - LAP),
          "and written back");
    return failures ? 1 : 0;
}
