#include "core/guards/tracks/season_track_logic.hpp"

#include <cstdio>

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

int main()
{
    namespace st = runtime::season_track;
    uint64_t slot = 0;
    CHECK(st::event_slot(0x1000, 0x1000 + 24 * 8, 0, slot) && slot == 0x1000, "event 0 is the first pointer");
    CHECK(st::event_slot(0x1000, 0x1000 + 24 * 8, 23, slot) && slot == 0x1000 + 23 * 8, "the last event is found");
    CHECK(!st::event_slot(0x1000, 0x1000 + 24 * 8, 24, slot), "an index past the events is refused");
    CHECK(!st::event_slot(0, 0, 0, slot), "no event vector is refused");
    CHECK(!st::event_slot(0x1000, 0x0f00, 0, slot), "an end before the begin is refused");
    CHECK(!st::event_slot(0x1000, 0x1004, 0, slot), "a vector that is not whole pointers is refused");
    CHECK(!st::event_slot(0x1000, 0x1000 + (st::MAX_EVENTS + 1) * 8, 0, slot), "an absurd event count is refused");
    CHECK(st::owns_track(88, 88) && st::owns_track(0x1158, 88), "the byte the loop read matches the stored one");
    CHECK(!st::owns_track(3, 88), "another event's byte is left alone");
    return failures ? 1 : 0;
}
