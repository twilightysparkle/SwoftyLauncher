#include "core/guards/career/team_activity_logic.hpp"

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

namespace ta = runtime::team_activity;

struct Context {
    uint64_t rcx = 0, r14 = 0, rip = 0;
};

// F1_25.exe+0x2321f58 of Steam build 26566308.
static const uint8_t STEAM[] = {0x48, 0x01, 0xd9, 0x48, 0x8d, 0x3d, 0x55, 0xcd, 0x3e, 0x03, 0x48, 0x89, 0xfa,
                                0xe8, 0x96, 0xf1, 0x48, 0xfe, 0x41, 0xbe, 0xe8, 0x00, 0x00, 0x00, 0x49, 0x8b,
                                0x8f, 0x48, 0x01, 0x00, 0x00, 0x4c, 0x01, 0xf1, 0x48, 0x89, 0xfa, 0xe8, 0x7e,
                                0xf1, 0x48, 0xfe, 0x4c, 0x8b, 0xbe, 0xe8, 0x03, 0x00, 0x00};

int main()
{
    static_assert(ta::CODE_BYTES == sizeof STEAM);
    uint8_t code[ta::CODE_BYTES];
    for (size_t i = 0; i < sizeof code; ++i)
        code[i] = STEAM[i];
    CHECK(ta::code_is_read(code), "the code as the Steam build has it");
    code[6] ^= 0xff;
    CHECK(ta::code_is_read(code), "a moved string is the same code");
    code[ta::SKIP] ^= 0xff;
    CHECK(!ta::code_is_read(code), "another instruction where the skip lands is not");

    Context c{0, 7, 0x1000};
    CHECK(ta::skip_missing(c, 0x1000) && c.rip == 0x102a && c.r14 == 0xe8,
          "with no end block the game goes on past both calls, with the name it sets there");
    Context has{0x5000, 7, 0x1000};
    CHECK(!ta::skip_missing(has, 0x1000) && has.rip == 0x1000 && has.r14 == 7, "a block that is there is left to the game");
    Context unknown{0, 7, 0x1000};
    CHECK(!ta::skip_missing(unknown, 0) && unknown.rip == 0x1000, "without the site nothing changes");

    return failures ? 1 : 0;
}
