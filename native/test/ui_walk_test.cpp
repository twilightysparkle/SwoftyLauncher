#include "core/guards/engine/ui_walk_logic.hpp"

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
    namespace uw = runtime::ui_walk;

    uint8_t exit[sizeof uw::EXIT_BYTES];
    std::memcpy(exit, uw::EXIT_BYTES, sizeof exit);
    CHECK(uw::exit_site(0x14416d09d, exit) == 0x14416d09dull - 0xc1, "the exit is the epilogue 0xc1 bytes before the abort");
    CHECK(uw::exit_site(0x14416d09d, exit) == 0x14416cfdcull, "on Steam 26566308 that is +0x416cfdc");
    exit[3] ^= 1;
    CHECK(uw::exit_site(0x14416d09d, exit) == 0, "bytes that are not the exit are refused");
    CHECK(uw::exit_site(0x14416d09d, nullptr) == 0, "an unreadable exit is refused");
    CHECK(uw::exit_site(0x10, uw::EXIT_BYTES) == 0, "an abort below the exit distance is refused");

    uw::Tally tally;
    uint64_t n = 0;
    CHECK(tally.hit(n) && n == 1, "the first stop is logged");
    CHECK(tally.hit(n) && tally.hit(n) && n == 3, "the first three stops are logged");
    CHECK(!tally.hit(n) && n == 4, "the fourth is not");
    tally.stopped = 598;
    CHECK(!tally.hit(n) && n == 599, "stop 599 is not logged");
    CHECK(tally.hit(n) && n == 600, "every 600th is");
    CHECK(tally.stopped.load() == 600, "every stop is counted");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
