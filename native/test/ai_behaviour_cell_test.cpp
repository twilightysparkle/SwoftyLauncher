#include "core/guards/ai/ai_behaviour_cell_logic.hpp"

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
    namespace bc = runtime::ai_behaviour_cell;

    uint64_t empty = 0;
    uint64_t there = 0x7ff612340000ull;
    CHECK(bc::missing(&empty), "a cell holding no record is skipped");
    CHECK(!bc::missing(&there), "a cell holding a record runs the game's code");
    CHECK(bc::missing(nullptr), "a missing cell is skipped");

    const uint8_t je[6] = {0x0f, 0x84, 0x47, 0x04, 0x00, 0x00};
    CHECK(bc::zero_branch(0x14062598e, je) == 0x14062598eull + 7 + 6 + 0x447, "the zero branch is the je that follows the test");
    const uint8_t back[6] = {0x0f, 0x84, 0xf0, 0xff, 0xff, 0xff};
    CHECK(bc::zero_branch(0x1000, back) == 0x1000ull + 13 - 16, "a backwards je resolves below the site");
    const uint8_t other[6] = {0x0f, 0x85, 0x47, 0x04, 0x00, 0x00};
    CHECK(bc::zero_branch(0x1000, other) == 0, "anything but a je is refused");

    bc::Tally tally;
    CHECK(tally.first(), "the first skip is logged");
    CHECK(!tally.first(), "later skips are not logged");
    CHECK(tally.skipped.load() == 2, "every skip is counted");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
