// Host-native unit test for which command list slot the overlay's renderer records a frame in
// (native/src/core/hud/overlay/slot_logic.hpp): a ring while the GPU keeps up, one more slot whenever every slot is
// still on the GPU, and a skipped frame only past the most slots. Built and run by
// native/test/run_tests.sh overlay_slots.

#include "core/hud/overlay/slot_logic.hpp"

#include <cstdio>

using namespace hud::overlay;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

struct Ring {
    uint64_t done_at[MAX_SLOTS] = {}, submitted = 0;
    unsigned count = SLOTS_AT_START, next = 0, skipped = 0;

    // A presented frame with `behind` earlier ones still on the GPU.
    void frame(uint64_t behind)
    {
        const uint64_t completed = submitted > behind ? submitted - behind : 0;
        const int k = pick_slot(done_at, count, next, completed);
        if (k < 0) {
            skipped++;
            return;
        }
        if (unsigned(k) == count)
            count++;
        CHECK(done_at[k] <= completed);
        done_at[k] = ++submitted;
        next = (unsigned(k) + 1) % count;
    }

    void play(int frames, uint64_t behind)
    {
        for (int i = 0; i < frames; i++)
            frame(behind);
    }
};

int main()
{
    Ring keeping_up;
    keeping_up.play(100, 2);
    CHECK(keeping_up.count == SLOTS_AT_START && !keeping_up.skipped);

    // Four buffers and GPU bound: four or five frames in flight.
    Ring bound;
    bound.play(100, 3);
    CHECK(bound.count == 4 && !bound.skipped);
    bound.play(100, 5);
    CHECK(bound.count == 6 && !bound.skipped);
    bound.play(100, 1);
    CHECK(bound.count == 6 && !bound.skipped);

    Ring stuck;
    stuck.play(MAX_SLOTS - 1, ~0ull);
    CHECK(stuck.count == MAX_SLOTS - 1);
    stuck.play(20, ~0ull);
    CHECK(stuck.count == MAX_SLOTS && stuck.skipped == 19);

    const uint64_t done[3] = {5, 3, 4};
    CHECK(pick_slot(done, 3, 0, 3) == 1);
    CHECK(pick_slot(done, 3, 2, 4) == 2);
    CHECK(pick_slot(done, 3, 0, 2) == 3);
    CHECK(pick_slot(done, 3, 1, ~0ull) == 1);

    GrowBackoff grow;
    CHECK(grow.may_try(0));
    CHECK(grow.failed(100));
    CHECK(!grow.may_try(100 + GROW_RETRY_MS - 1));
    CHECK(grow.may_try(100 + GROW_RETRY_MS));
    CHECK(!grow.failed(100 + GROW_RETRY_MS));

    std::printf(g_fail ? "%d check(s) failed\n" : "overlay slots: all checks passed\n", g_fail);
    return g_fail != 0;
}
