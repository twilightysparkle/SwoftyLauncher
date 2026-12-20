#include "core/guards/session/results_points_logic.hpp"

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
    namespace rp = runtime::results_points;

    const uint64_t empty = 0x7ff612340000ull;
    const uint64_t found = 0x3457c4310ull;
    CHECK(rp::missing(0), "a session with no points record is replaced");
    CHECK(!rp::missing(found), "a points record that was found runs the game's code");
    CHECK(rp::record_to_read(0, empty) == empty, "a missing record reads the empty block");
    CHECK(rp::record_to_read(found, empty) == found, "a found record is read as it is");
    CHECK(rp::BLOCK_BYTES >= 0x18, "the empty block covers the entry vector at +0x08 and +0x10");

    rp::Tally tally;
    CHECK(tally.first(), "the first replacement is logged");
    CHECK(!tally.first(), "later replacements are not logged");
    CHECK(tally.filled.load() == 2, "every replacement is counted");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
