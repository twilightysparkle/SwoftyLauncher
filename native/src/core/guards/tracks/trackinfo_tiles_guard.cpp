#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/tracks/trackinfo_tiles_logic.hpp"

#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>

// TrackInformationSystem height tiles (re/bindings/game/site_Game_TrackInfoHeightBlockAlloc.json,
// site_Game_TrackInfoHeightBlockClear.json, site_Game_TrackInfoHeightTileGrowLimit.json and
// site_Game_TrackInfoBin_HeightTileCopy.json; F1_25.exe+0x47901bb, +0x47901d4, +0x4791d97 and +0x477df96 on the KB
// build, +0x4792b7b, +0x4792b94, +0x4794757 and +0x4780956 on Steam 26566308).
//
// The TrackInformationSystem (track wetness, puddles, rubber) keeps the ground height under the track as 128x128 u16
// tiles in ONE block that Game_TrackInformationSystem_Ctor allocates with a fixed size of 0x320000 bytes, 100 tiles
// (TIS+0xc88; a map at TIS+0xc40 gives each cell its tile index, TIS+0xc90 is the tile count).
// Game_TrackInfoBin_LoadHeightTiles copies every tile of a track's tod/trackinfo_<track>.trackinfobin into the block
// with no bound, so a file with more than 100 tiles writes over the next block of the TRACK_INFO heap and the game dies
// with 'Ne heap error 0x16 in heap TRACK_INFO' when the session ends. Game_TrackInformationSystem_SampleHeightTiles
// adds a tile at run time for a cell the file has none for, while the count is at most 99 (cmp ecx, 0x63): past 100
// tiles a cell gets no tile. A long track cannot cover its lap with 100 tiles (a 25 km Nordschleife build covers about
// half of its AI gates with the 93 that fit).
//
// With SWOFTY_TRACKINFO_TILES set, the guard changes the three places the 100 lives in and bounds the copy:
// - at the instruction after mov edx, 0x320000 it writes the chosen block size to rdx (the allocation);
// - before the memset that follows it writes the same size to r8 and remembers the block;
// - it patches the three bytes of cmp ecx, 0x63 so the game adds tiles up to the chosen count (cmp ecx, 0x7f for 128
//   tiles, cmp ch, n/256 - 1 for a multiple of 256);
// - before the trackinfobin memcpy it lowers r8 to the block size, so a file with more tiles than the block no longer
//   writes past it (its last tiles are missing instead, with a log line).
// Tile indices are u32 from the map and every reader computes block + index * 0x8000 with no other bound, so nothing
// else is sized from the 100. Cost: 0x8000 bytes per tile, 8 MiB for 256 tiles instead of 3.1 MiB.
//
// Off unless SWOFTY_TRACKINFO_TILES is set: on = 256 tiles, a number = that many tiles (rounded up to 128 or a multiple
// of 256, at most 512); 0 or off, or unset, leaves the game's block.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (trackinfo height tiles)";
constexpr const char *ALLOC = "site_Game_TrackInfoHeightBlockAlloc";
constexpr const char *CLEAR = "site_Game_TrackInfoHeightBlockClear";
constexpr const char *LIMIT = "site_Game_TrackInfoHeightTileGrowLimit";
constexpr const char *COPY = "site_Game_TrackInfoBin_HeightTileCopy";
constexpr const char *ENV = "SWOFTY_TRACKINFO_TILES";

// TrackInformationSystem +0xc88: the height-tile block.
constexpr size_t kBlock = 0xc88;

namespace guards = swofty_core::guards;
namespace ti = runtime::trackinfo_tiles;

constinit ti::Choice choice;
// The bytes the patch mixin writes over cmp ecx, 0x63; admit() fills them before the set is offered.
constinit uint8_t limit[3] = {ti::kStockLimit[0], ti::kStockLimit[1], ti::kStockLimit[2]};
// The block the clear site last saw the game allocate with the guard's size.
constinit std::atomic<uintptr_t> sized_block{0};

guards::LogFirst<4> blocks{"height-tile blocks"};
guards::LogFirst<4> oddities{"height-tile oddities"};
guards::LogFirst<8> copies{"trackinfobin loads"};

// rdx = the block size the game is about to allocate.
void alloc(SwoftyContext *c)
{
    if (c->rdx == ti::kStockBytes) {
        c->rdx = ti::block_bytes(choice.tiles);
        return;
    }
    if (auto line = oddities.note())
        swofty::log("[trackinfo] height tiles: the game asked for a block of 0x%llx bytes, not 0x%llx; left as it is%s",
                    (unsigned long long)c->rdx, (unsigned long long)ti::kStockBytes, line.tail);
}

// rax = the block, r8 = the bytes the game is about to clear.
void clear(SwoftyContext *c)
{
    if (!c->rax) {
        if (auto line = oddities.note())
            swofty::log("[trackinfo] height tiles: the block of %u tiles did not allocate (heap TRACK_INFO_HEIGHT); lower %s%s",
                        choice.tiles, ENV, line.tail);
        return;
    }
    if (c->r8 != ti::kStockBytes)
        return;
    c->r8 = ti::block_bytes(choice.tiles);
    sized_block.store(c->rax);
    if (auto line = blocks.note())
        swofty::log("%s%s", ti::block_line(choice.tiles).c_str(), line.tail);
}

// rdi = the TrackInformationSystem, r8 = the tile bytes of the trackinfobin (signed, unchecked by the game).
void copy(SwoftyContext *c)
{
    uintptr_t block = *reinterpret_cast<uintptr_t *>(c->rdi + kBlock);
    bool ours = block && block == sized_block.load();
    uint32_t tiles = ours ? choice.tiles : ti::kStockTiles;
    int64_t wanted = int64_t(c->r8);
    uint64_t now = ti::bounded(wanted, ti::block_bytes(tiles));
    c->r8 = now;
    if (!ours) {
        if (auto line = oddities.note())
            swofty::log("[trackinfo] height tiles: this TrackInformationSystem's block was not made with the guard's size, so "
                        "it holds the game's %u tiles while the run-time limit is %u; restart the game%s",
                        ti::kStockTiles, choice.tiles, line.tail);
    }
    if (auto line = copies.note())
        swofty::log("%s%s", ti::copy_line(wanted, now, tiles).c_str(), line.tail);
}

class TrackInfoTiles final : public guards::SiteGuard {
public:
    TrackInfoTiles()
        : SiteGuard(guards::CoreSetId::trackinfo_tiles,
                    {
                        .set = MIXIN,
                        .name = "[trackinfo] height tiles",
                        .env = "SWOFTY_TRACKINFO_TILES",
                        .needs = {ALLOC, CLEAR, LIMIT, COPY},
                        .mixins = {{ALLOC, SWOFTY_MIXIN_SITE, 100, (void *)&alloc, nullptr},
                                   {CLEAR, SWOFTY_MIXIN_SITE, 100, (void *)&clear, nullptr},
                                   {LIMIT, SWOFTY_MIXIN_WITH_ARG(SWOFTY_MIXIN_PATCH, 3), 100, (void *)limit, nullptr},
                                   {COPY, SWOFTY_MIXIN_SITE, 100, (void *)&copy, nullptr}},
                        .armed = "the TrackInformationSystem's height-tile block holds SWOFTY_TRACKINFO_TILES tiles instead of "
                                 "the game's 100, so a trackinfobin with more than 100 tiles loads without writing past the "
                                 "block and the game adds tiles up to that count",
                    })
    {
    }

private:
    bool admit() override
    {
        char v[16] = {};
        DWORD n = GetEnvironmentVariableA(ENV, v, sizeof v);
        std::string from = ENV;
        std::string built;
        if (!n) {
            built = ti::from_assets(runtime::config()[ti::kAssetsKey].num(0));
            if (built.empty()) {
                swofty::log("[trackinfo] height tiles off: %s is not set (on, or a number of tiles above 100, turns it on) "
                            "and %s has no %s",
                            ENV, runtime::config_source().c_str(), ti::kAssetsKey);
                return false;
            }
            from = std::string(ti::kAssetsKey) + " in " + runtime::config_source();
            swofty::log("[trackinfo] height tiles: %s is not set; %s asks for %s tiles (a track in this profile needs "
                        "more than the game's %u)",
                        ENV, from.c_str(), built.c_str(), ti::kStockTiles);
        }
        choice = ti::choose(n ? (n < sizeof v ? v : "?") : built.c_str());
        std::string line = ti::choice_line(choice, from.c_str());
        if (!line.empty())
            swofty::log("%s", line.c_str());
        if (!choice.tiles)
            return false;
        auto bytes = ti::limit_bytes(choice.tiles);
        std::memcpy(limit, bytes.data(), sizeof limit);
        return true;
    }
};

TrackInfoTiles guard;

}
