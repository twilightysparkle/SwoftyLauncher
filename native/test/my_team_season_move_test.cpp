#include "core/career/my_team/season_move_logic.hpp"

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

using namespace career::my_team::season_move_logic;

int main()
{
    const uint32_t open = 12, closed = 486, free_agent = NO_TEAM;
    std::vector<Row> rows = {{open, 0}, {open, 1}, {closed, 2}, {closed, 3}, {free_agent, 0}, {7, NO_POSITION}};

    CHECK(has_race_seat(rows, open), "a team with a car in position 0 or 1 holds a race seat");
    CHECK(!has_race_seat(rows, closed), "a team with only reserves in positions 2 and 3 holds none");
    CHECK(has_race_seat(rows, 7), "a row with no position counts as a race seat, as the game's map builder reads it");
    CHECK(!has_race_seat(rows, free_agent), "the no-team key is never a seat");
    CHECK(!has_race_seat(rows, 99), "a team with no rows holds none");

    CHECK(skip(rows, closed << 16), "a move onto the closed team is skipped");
    CHECK(skip(rows, (closed << 16) | 0x10), "the key's low bytes do not matter");
    CHECK(!skip(rows, open << 16), "a move onto a team with a race seat goes ahead");
    CHECK(!skip(rows, NO_TEAM << 16), "a move to no team goes ahead as the game has it");
    CHECK(!skip({}, closed << 16), "an unreadable entrant list goes ahead");

    return failures ? 1 : 0;
}
