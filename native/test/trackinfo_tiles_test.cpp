// Host-native unit test for the TrackInfo height tiles guard (native/src/core/guards/tracks/trackinfo_tiles_logic.hpp):
// the block size it chooses from SWOFTY_TRACKINFO_TILES, the three bytes it writes over the game's run-time tile limit,
// the bound on the trackinfobin copy, and, on a transcription of the game's block (Game_TrackInformationSystem_Ctor),
// loader (Game_TrackInfoBin_LoadHeightTiles) and run-time add (Game_TrackInformationSystem_SampleHeightTiles), that a
// file or a lap with more than 100 tiles stays inside the block. Built and run by native/test/run_tests.sh
// trackinfo_tiles.

#include "core/guards/tracks/trackinfo_tiles_logic.hpp"

#include <cstdio>
#include <cstring>
#include <vector>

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

namespace ti = runtime::trackinfo_tiles;

namespace {

// The TRACK_INFO heap around the height-tile block: the block, then the next block's header. The game's loader copies
// the file's tile bytes with no bound; `bound` is the guard's copy site. The run-time add writes one tile at
// block + count * 0x8000 while the limit bytes let it.
struct System {
    std::vector<uint8_t> heap;
    uint64_t block = 0;
    uint32_t count = 0;
    std::array<uint8_t, 3> limit = ti::kStockLimit;
    static constexpr uint8_t kNext = 0xA5;
    static constexpr size_t kTail = 0x10000;

    explicit System(uint32_t tiles) : heap(ti::block_bytes(tiles) + kTail, kNext), block(ti::block_bytes(tiles))
    {
        std::memset(heap.data(), 0, block);
    }

    // Returns false when the copy would leave the model heap altogether.
    bool load(uint32_t file_tiles, bool bound)
    {
        uint64_t n = ti::block_bytes(file_tiles);
        if (bound)
            n = ti::bounded(int64_t(n), block);
        if (n > heap.size())
            n = heap.size();
        std::memset(heap.data(), 0x11, n);
        count = file_tiles;
        return true;
    }

    // One sample of a cell with no tile.
    void sample_new_cell()
    {
        if (!ti::adds_tile(limit, count))
            return;
        uint64_t at = uint64_t(count) * ti::kTileBytes;
        if (at + ti::kTileBytes <= heap.size())
            std::memset(heap.data() + at, 0x22, ti::kTileBytes);
        count++;
    }

    bool next_block_intact() const
    {
        for (size_t i = block; i < heap.size(); i++)
            if (heap[i] != kNext)
                return false;
        return true;
    }
};

uint32_t grown(uint32_t tiles, const std::array<uint8_t, 3> &limit, uint32_t start, uint32_t samples, bool *intact)
{
    System s(tiles);
    s.limit = limit;
    s.count = start;
    for (uint32_t i = 0; i < samples; i++)
        s.sample_new_cell();
    *intact = s.next_block_intact();
    return s.count;
}

}

static_assert(ti::kStockBytes == 0x320000, "the game's block is 100 tiles of 0x8000 bytes");
static_assert(ti::kStockTiles < 128 && ti::kDefault == ti::fit(ti::kDefault) && ti::kMax == ti::fit(ti::kMax),
              "the default and the maximum are sizes the limit bytes can express");

int main()
{
    ti::Choice c = ti::choose(nullptr);
    CHECK(c.tiles == 0 && !c.bad_env, "unset: off");
    c = ti::choose("");
    CHECK(c.tiles == 0 && !c.bad_env, "empty: off");
    c = ti::choose("on");
    CHECK(c.tiles == ti::kDefault, "on: 256 tiles");
    c = ti::choose("256");
    CHECK(c.tiles == 256 && !c.rounded && !c.clamped, "256");
    c = ti::choose("128");
    CHECK(c.tiles == 128 && !c.rounded, "128");
    c = ti::choose("101");
    CHECK(c.tiles == 128 && c.rounded, "101 rounds up to 128");
    c = ti::choose("190");
    CHECK(c.tiles == 256 && c.rounded, "190 rounds up to 256");
    c = ti::choose("300");
    CHECK(c.tiles == 512 && c.rounded, "300 rounds up to 512");
    c = ti::choose("9999");
    CHECK(c.tiles == ti::kMax && c.clamped && !c.rounded, "above the maximum: 512");
    for (const char *stock : {"1", "99", "100"}) {
        c = ti::choose(stock);
        CHECK(c.tiles == 0 && c.stock && !c.bad_env, "no more than 100: off, with a line");
    }
    for (const char *bad : {"abc", "12x", "-5", "+5", " 5", "1e4", "ON", "?"}) {
        c = ti::choose(bad);
        CHECK(c.bad_env && c.tiles == 0, "not a number: off, with a line");
    }
    CHECK(!ti::choice_line(ti::choose("abc"), "V").empty() && !ti::choice_line(ti::choose("50"), "V").empty() &&
              !ti::choice_line(ti::choose("190"), "V").empty() && !ti::choice_line(ti::choose("9999"), "V").empty() &&
              ti::choice_line(ti::choose("256"), "V").empty() && ti::choice_line(ti::choose("on"), "V").empty(),
          "a line only for a bad, stock, rounded or clamped value");

    // The build's trackinfo_tiles in swofty/assets.json, read when the variable is unset: the same choice as the number.
    CHECK(ti::from_assets(0).empty() && ti::from_assets(-3).empty(), "assets: no key or no number asks for nothing");
    CHECK(ti::choose(ti::from_assets(256).c_str()).tiles == 256 && ti::choose(ti::from_assets(512).c_str()).tiles == 512,
          "assets: 256 and 512 are the build's sizes");
    CHECK(ti::choose(ti::from_assets(9999).c_str()).tiles == ti::kMax && ti::choose(ti::from_assets(100).c_str()).stock,
          "assets: a number past the maximum is clamped, one within the game's block leaves it");

    CHECK(ti::block_bytes(256) == 0x800000 && ti::block_bytes(512) == 0x1000000, "8 MiB at 256, 16 MiB at 512");

    // The limit bytes: the game's own decide 100 tiles, the guard's decide exactly the block's tiles.
    CHECK(ti::adds_tile(ti::kStockLimit, 99) && !ti::adds_tile(ti::kStockLimit, 100), "game: adds up to 100 tiles");
    bool exact = true;
    for (uint32_t tiles : {128u, 256u, 512u}) {
        auto b = ti::limit_bytes(tiles);
        exact &= ti::adds_tile(b, 0) && ti::adds_tile(b, tiles - 1) && !ti::adds_tile(b, tiles) && !ti::adds_tile(b, tiles + 1);
        for (uint32_t n = 0; n < 2048; n++)
            exact &= ti::adds_tile(b, n) == (n < tiles);
    }
    CHECK(exact, "guard: the limit bytes add a tile exactly while the count is below the block's tiles");
    auto b128 = ti::limit_bytes(128), b256 = ti::limit_bytes(256), b512 = ti::limit_bytes(512);
    CHECK(b128[0] == 0x83 && b128[1] == 0xF9 && b128[2] == 0x7F, "128: cmp ecx, 0x7f");
    CHECK(b256[0] == 0x80 && b256[1] == 0xFD && b256[2] == 0x00, "256: cmp ch, 0");
    CHECK(b512[0] == 0x80 && b512[1] == 0xFD && b512[2] == 0x01, "512: cmp ch, 1");

    CHECK(ti::bounded(0x320000, 0x320000) == 0x320000, "copy: a full block is copied whole");
    CHECK(ti::bounded(0x350000, 0x320000) == 0x320000, "copy: more than the block is cut to the block");
    CHECK(ti::bounded(-1, 0x320000) == 0 && ti::bounded(0, 0x320000) == 0, "copy: a negative or empty size copies nothing");

    // The confirmed crash: 106 tiles in the game's block overwrite the next heap block.
    System stock(ti::kStockTiles);
    stock.load(106, false);
    CHECK(!stock.next_block_intact(), "game: a 106-tile trackinfobin writes past the 100-tile block");
    System fixed(256);
    fixed.load(106, true);
    CHECK(fixed.next_block_intact() && fixed.count == 106, "256: the 106 tiles load inside the block");
    System big(256);
    big.load(256, true);
    CHECK(big.next_block_intact(), "256: a 256-tile trackinfobin fills the block exactly");
    System over(256);
    over.load(300, true);
    CHECK(over.next_block_intact(), "256: a 300-tile trackinfobin is cut at the block");
    over.sample_new_cell();
    CHECK(over.count == 300 && over.next_block_intact(), "256: with more tiles than the block the game adds none");

    bool intact = false;
    CHECK(grown(ti::kStockTiles, ti::kStockLimit, 93, 1000, &intact) == 100 && intact, "game: 93 tiles grow to 100 and stop");
    CHECK(grown(256, ti::limit_bytes(256), 93, 1000, &intact) == 256 && intact, "256: 93 tiles grow to 256 and stop");
    CHECK(grown(128, ti::limit_bytes(128), 0, 1000, &intact) == 128 && intact, "128: an empty block grows to 128 and stop");
    CHECK(grown(512, ti::limit_bytes(512), 500, 1000, &intact) == 512 && intact, "512: grows to 512 and stops");

    CHECK(ti::copy_line(0x350000, 0x320000, 100).find("missing") != std::string::npos &&
              ti::copy_line(0x320000, 0x320000, 256).find("missing") == std::string::npos,
          "the copy line names a cut file");

    if (failures) {
        printf("%d check(s) failed\n", failures);
        return 1;
    }
    printf("all checks passed\n");
    return 0;
}
