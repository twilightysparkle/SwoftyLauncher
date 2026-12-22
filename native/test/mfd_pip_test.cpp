#include "core/guards/frontend/mfd_pip_guard_logic.hpp"

#include <cstdio>
#include <cstring>

namespace pip = runtime::mfd_pip;

// Steam build 26566308 from F1_25.exe+0x153f2b6.
static const uint8_t PIP_UPDATE[] = {
    0x48, 0xc1, 0xe1, 0x06, 0x48, 0x03, 0x8e, 0xf8, 0x02, 0x00, 0x00, 0x48, 0x8d, 0x15, 0xc8, 0x0e, 0x1b, 0x04, 0xe8, 0x33,
    0x1e, 0x27, 0xff, 0x8b, 0x8e, 0xa0, 0x02, 0x00, 0x00, 0x39, 0xcd, 0x74, 0x3f, 0x3b, 0x8e, 0x9c, 0x02, 0x00, 0x00, 0x73,
    0x17, 0x48, 0xc1, 0xe1, 0x06, 0x48, 0x03, 0x8e, 0xf8, 0x02, 0x00, 0x00, 0x48, 0x8d, 0x15, 0x8d, 0x0e, 0x1b, 0x04, 0xe8,
    0x0a, 0x1e, 0x27, 0xff, 0x89, 0xae, 0xa0, 0x02, 0x00, 0x00, 0x48, 0xc1, 0xe7, 0x06, 0x48, 0x03, 0xbe, 0xf8, 0x02, 0x00,
    0x00, 0x48, 0x8d, 0x15, 0x82, 0x0e, 0x1b, 0x04, 0x48, 0x89, 0xf9, 0xe8, 0xea, 0x1d, 0x27, 0xff};

// Each hook sits on the lea of the string, right after the add that makes the holder.
static bool follows_holder_add(uintptr_t at, uint8_t modrm)
{
    const uint8_t add[] = {0x48, 0x03, modrm, 0xf8, 0x02, 0x00, 0x00, 0x48, 0x8d, 0x15};
    return !std::memcmp(PIP_UPDATE + at - 7, add, sizeof add);
}

static int failures;

#define CHECK(c, what)                                                                                                           \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL: %s\n", what);                                                                                     \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

int main()
{
    constexpr uintptr_t begin = 0x13a45380, end = begin + 6 * pip::HOLDER_BYTES;
    for (size_t page = 0; page < 6; page++)
        CHECK(!pip::past_pips(begin + page * pip::HOLDER_BYTES, end), "the game's six pages keep their pips");
    CHECK(pip::past_pips(begin + 6 * pip::HOLDER_BYTES, end), "the seventh page is past the pips");
    CHECK(pip::page_of(begin + 6 * pip::HOLDER_BYTES, end, 6) == 6, "the seventh page is page 6");
    CHECK(pip::page_of(begin + 7 * pip::HOLDER_BYTES, end, 6) == 7, "the eighth page is page 7");
    CHECK(follows_holder_add(pip::COUNT_HOOK_AT, 0x8e), "the open page's pip after a count change is hooked, holder in rcx");
    CHECK(follows_holder_add(pip::LEAVE_HOOK_AT, 0x8e), "the left page's pip is hooked, holder in rcx");
    CHECK(follows_holder_add(pip::PAGE_MATCH_AT + pip::PAGE_HOOK_AT, 0xbe), "the open page's pip is hooked, holder in rdi");
    return failures ? 1 : 0;
}
