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

    const uint64_t record = 0x7936d00, stock = 43, with_added = 102;
    CHECK(st::row_of(0, stock, record) == st::Row::present && st::row_of(42, with_added, record) == st::Row::present,
          "a stock track has its row, with and without added tracks");
    CHECK(st::row_of(98, with_added, record) == st::Row::present && st::row_of(101, with_added, record) == st::Row::present,
          "an added track this game has is left alone");
    CHECK(st::row_of(88, with_added, 0) == st::Row::empty && st::row_of(43, with_added, 0) == st::Row::empty,
          "an id between the stock and the added tracks is an empty row");
    CHECK(st::row_of(88, stock, 0) == st::Row::past_end && st::row_of(43, stock, 0) == st::Row::past_end &&
              st::row_of(102, with_added, 0) == st::Row::past_end,
          "an id above the highest is past the end");
    CHECK(st::track_of_offset(88 << 4) == 88 && st::track_of_offset(255 << 4) == 255 && st::track_of_offset(0) == 0,
          "the track id comes back from its row offset");
    CHECK(st::owns_track(88, st::track_of_offset(88 << 4)) && !st::owns_track(88, 88 << 4),
          "the empty row path matches the stored byte by its id, not its offset");

    struct Registers {
        uint64_t rdx, rdi, r8, rbp;
    };
    const uint64_t zeros = 0x1000;
    uint8_t stored = 88;
    int told = 0;
    uint32_t told_track = 0, told_event = 0;
    bool plugin = true;
    auto tell = [&](uint32_t track, uint32_t event) {
        told++;
        told_track = track;
        told_event = event;
        return plugin;
    };
    auto zero = [&](uint64_t track) {
        if (st::owns_track(stored, track))
            stored = 0;
    };
    Registers empty{with_added, 0, 88 << 4, 3};
    CHECK(st::fill_empty_row(empty, zeros, tell, zero) == st::Fix::filled && empty.rdi == zeros && stored == 0,
          "an empty row, a plugin that answers: the empty record, and the event's track becomes 0");
    CHECK(told == 1 && told_track == 88 && told_event == 3, "the plugin is told that event's track exactly once");

    told = 0;
    stored = 98;
    Registers present{with_added, record, 98 << 4, 0};
    CHECK(st::fill_empty_row(present, zeros, tell, zero) == st::Fix::none && present.rdi == record && stored == 98 && told == 0,
          "a row with a record is left as the game loaded it and not reported");

    told = 0;
    stored = 88;
    Registers past{stock, 0, 88, 1};
    CHECK(st::fill_past_end(past, zeros, tell, zero) == st::Fix::filled && past.rdi == zeros && stored == 0 && told == 1 &&
              told_track == 88 && told_event == 1,
          "past the end, a plugin that answers: filled, and the plugin is told once");

    plugin = false;
    stored = 88;
    Registers alone_past{stock, 0, 88, 0};
    CHECK(st::fill_past_end(alone_past, zeros, tell, zero) == st::Fix::filled && alone_past.rdi == zeros && stored == 0,
          "past the end, no plugin that answers: the join goes on with track 0, as before");

    stored = 88;
    Registers alone{with_added, 0, 88 << 4, 0};
    CHECK(st::fill_empty_row(alone, zeros, tell, zero) == st::Fix::unanswered && alone.rdi == 0 && stored == 88,
          "an empty row, no plugin that answers: left to the game, as before");
    return failures ? 1 : 0;
}
