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

    const uint8_t second[6] = {0x0f, 0x84, 0x99, 0xfb, 0xff, 0xff};
    const uint64_t site = 0x140625defull;
    CHECK(bc::je_target(site + bc::SECOND_JE, second) == 0x14062599bull,
          "the second load's je goes back to the game's zero path, far below it");

    struct Registers {
        uint64_t rdx, r14, rip;
    };
    Registers gone{reinterpret_cast<uint64_t>(&empty), 3, site};
    CHECK(bc::skip_second(gone, 0x14062599bull), "the second load skips a cell holding no record");
    CHECK(gone.rip == 0x14062599bull && gone.r14 == 7, "and continues on the zero path with r14 at 7");
    Registers kept{reinterpret_cast<uint64_t>(&there), 3, site};
    CHECK(!bc::skip_second(kept, 0x14062599bull) && kept.rip == site && kept.r14 == 3,
          "the second load leaves a cell holding a record to the game");
    Registers none{0, 3, site};
    CHECK(bc::skip_second(none, 0x14062599bull) && none.r14 == 7, "the second load skips a missing cell");

    bc::Tally tally;
    CHECK(tally.first(), "the first skip is logged");
    CHECK(!tally.first(), "later skips are not logged");
    CHECK(tally.skipped.load() == 2, "every skip is counted");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
