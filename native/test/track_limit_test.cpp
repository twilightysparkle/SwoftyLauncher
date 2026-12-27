// Host-native unit test for the core's track limit guard (native/src/core/guards/tracks/track_limit_logic.hpp).
// Built and run by native/test/run_tests.sh track_limit.

#include "core/guards/tracks/track_limit_logic.hpp"

#include <cstdio>
#include <cstring>

namespace tl = runtime::track_limit;

// Steam build 26566308 from F1_25.exe+0x2aeab87 and from +0x2abd79b.
static const uint8_t TRACK_BIT[] = {0x83, 0xf8, 0x40, 0x0f, 0x83, 0xe2, 0x01, 0x00, 0x00, 0x48, 0x8b, 0x4c, 0x24,
                                    0x38, 0x48, 0x0f, 0xab, 0xc1, 0x48, 0x89, 0x4c, 0x24, 0x38, 0xff, 0xc0, 0xe9};
static const uint8_t INDEX[] = {0x83, 0xff, 0x40, 0x73, 0x4a, 0x48, 0x8b, 0x86, 0x60, 0x01, 0x00, 0x00,
                                0x48, 0x0f, 0xa3, 0xf8, 0x73, 0x6b, 0x89, 0xf8, 0x48, 0x83, 0xc4, 0x48};

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    expect(!tl::wanted(0) && !tl::wanted(64), "a build that asks for no more than 64 tracks leaves the game alone");
    expect(tl::wanted(254), "a build that asks for 254 gets the guard");
    const uint8_t inc[] = {0xff, 0xc0, 0xe9}, ret[] = {0x89, 0xf8, 0x48, 0x83, 0xc4, 0x48};
    expect(!std::memcmp(TRACK_BIT + tl::NEXT_TRACK_AT, inc, sizeof inc), "a track with no bit goes on at the inc eax");
    expect(!std::memcmp(INDEX + tl::INDEX_ALLOWED_AT, ret, sizeof ret), "an allowed index goes on at the mov eax, edi");

    constexpr uintptr_t begin = 0x20000;
    expect(tl::rows(begin, begin + 89 * 0x50).count == 89, "0x50 bytes are a row");
    expect(tl::rows(begin, begin).count == 0 && tl::rows(begin, 0).count == 0, "an empty option has no rows");
    expect(!tl::Rows{begin, 64}.past_bits() && tl::Rows{begin, 65}.past_bits(), "the mask holds 64 rows");

    const tl::Rows r{begin, 89};
    expect(!tl::names_row(63, r), "the game decides about an index the mask has a bit for");
    expect(tl::names_row(64, r) && tl::names_row(88, r), "a row past the mask can be chosen");
    expect(!tl::names_row(89, r) && !tl::names_row(0xffffffff, r), "an index past the rows cannot");
    expect(!tl::names_row(64, {begin, 64}), "an option with 64 rows takes no index from 64 up");

    // What the game lists for 89 rows: the 64 of the mask and some of the 25 past it, by the memory after the mask.
    static tl::Value game[tl::MAX_ROWS + 1];
    for (uint32_t i = 0; i < 89; i++)
        game[i] = {i, 0, begin + i * tl::ROW_BYTES};
    static struct {
        tl::ValueList list;
        uint64_t after = 0x5a5a5a5a5a5a5a5a;
    } caller;
    tl::keep_masked(caller.list, game, 77);
    expect(caller.list.count == 64 && caller.list.values[63].index == 63, "a caller gets the 64 rows of the mask");
    expect(caller.after == 0x5a5a5a5a5a5a5a5a, "and nothing is written past its list");
    game[1].index = 70;
    tl::keep_masked(caller.list, game, 3);
    expect(caller.list.count == 2 && caller.list.values[1].index == 2, "a row past the mask is left out");

    static tl::Value every[tl::MAX_ROWS];
    game[1].index = 1;
    tl::keep_masked(caller.list, game, 77);
    expect(tl::every_row(every, caller.list, r) == 89, "the settings row gets all 89");
    bool in_order = true;
    for (uint32_t i = 0; i < 89; i++)
        in_order &= every[i].index == i && every[i].row == begin + i * tl::ROW_BYTES;
    expect(in_order, "each index once, in order, with its own row");
    expect(tl::every_row(every, caller.list, {begin, tl::MAX_ROWS}) == tl::MAX_ROWS, "the longest list fits");
    expect(tl::every_row(every, caller.list, {begin, tl::MAX_ROWS + 1}) == 0, "a longer one stays the game's");
    expect(tl::every_row(every, caller.list, {begin, 64}) == 0, "an option the mask covers stays the game's");
    caller.list.count = 1;
    expect(tl::every_row(every, caller.list, r) == 0, "an option locked to one value stays locked");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
