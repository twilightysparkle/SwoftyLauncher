#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <string>

// The size of the TrackInformationSystem's height-tile block (trackinfo_tiles_guard.cpp): how many 128x128 tiles it
// holds, the bytes the guard writes over the game's run-time tile limit, and the bound on the trackinfobin copy. No
// Windows or game code, so the host unit test includes it.
namespace runtime::trackinfo_tiles {

// One height tile: 128 x 128 u16.
constexpr uint64_t kTileBytes = 0x8000;
// The game's block: 100 tiles (mov edx, 0x320000 in Game_TrackInformationSystem_Ctor).
constexpr uint32_t kStockTiles = 100;
constexpr uint64_t kStockBytes = kStockTiles * kTileBytes;
// The block size the guard sets for SWOFTY_TRACKINFO_TILES=on.
constexpr uint32_t kDefault = 256;
// The largest block the guard sets: 512 tiles are 16 MiB of the 52 MiB TRACK_INFO heap.
constexpr uint32_t kMax = 512;

// The game's run-time tile limit is cmp ecx, 0x63 (83 F9 63) followed by ja: three bytes, so the limits the guard can
// write there are 128 tiles (cmp ecx, 0x7f) and every multiple of 256 (cmp ch, n/256 - 1: 80 FD ib). A block is one of
// those sizes, so the limit and the block always agree.
constexpr uint32_t fit(uint32_t tiles) { return tiles <= 128 ? 128 : (tiles + 255) / 256 * 256; }

constexpr std::array<uint8_t, 3> kStockLimit = {0x83, 0xF9, 0x63};

// The three bytes for a block of `tiles` tiles (a value of fit): the game adds a tile while the count is below `tiles`.
constexpr std::array<uint8_t, 3> limit_bytes(uint32_t tiles)
{
    if (tiles == 128)
        return {0x83, 0xF9, 0x7F};
    return {0x80, 0xFD, uint8_t(tiles / 256 - 1)};
}

// What the game's test decides with these bytes for a tile count: true when it adds a tile (ja not taken).
constexpr bool adds_tile(const std::array<uint8_t, 3> &bytes, uint32_t count)
{
    if (bytes[0] == 0x83)
        return count <= bytes[2];
    return ((count >> 8) & 0xff) <= bytes[2];
}

struct Choice {
    // 0: the guard stays off.
    uint32_t tiles = 0;
    bool bad_env = false;
    bool clamped = false;
    bool rounded = false;
    // The variable asked for no more than the game's 100 tiles.
    bool stock = false;
};

// env: the variable's value, or null when unset. 0 and off are handled by the guard before this.
inline Choice choose(const char *env)
{
    Choice c;
    if (!env || !*env)
        return c;
    if (env[0] == 'o' && env[1] == 'n' && env[2] == 0) {
        c.tiles = kDefault;
        return c;
    }
    char *end = nullptr;
    unsigned long long n = env[0] >= '0' && env[0] <= '9' ? std::strtoull(env, &end, 10) : 0;
    if (!end || *end != '\0') {
        c.bad_env = true;
        return c;
    }
    if (n <= kStockTiles) {
        c.stock = true;
        return c;
    }
    if (n > kMax) {
        n = kMax;
        c.clamped = true;
    }
    c.tiles = fit(uint32_t(n));
    c.rounded = !c.clamped && c.tiles != n;
    return c;
}

// The key in swofty/assets.json the build writes for a profile with a track whose trackinfobin holds more tiles than
// the game's block (or whose manifest asks for more): a number of tiles, read when SWOFTY_TRACKINFO_TILES is unset.
constexpr const char *kAssetsKey = "trackinfo_tiles";

// The build's number as the variable would spell it, for choose(): empty when the build asked for nothing.
inline std::string from_assets(long long tiles) { return tiles > 0 ? std::to_string(tiles) : std::string(); }

constexpr uint64_t block_bytes(uint32_t tiles) { return uint64_t(tiles) * kTileBytes; }

// The bytes Game_TrackInfoBin_LoadHeightTiles may copy into a block of `capacity` bytes: `wanted` is what the file holds
// after its header (a signed count the game does not check).
constexpr uint64_t bounded(int64_t wanted, uint64_t capacity)
{
    if (wanted <= 0)
        return 0;
    return uint64_t(wanted) > capacity ? capacity : uint64_t(wanted);
}

inline std::string choice_line(const Choice &c, const char *env_name)
{
    char b[400];
    if (c.bad_env)
        std::snprintf(b, sizeof b,
                      "[trackinfo] %s is not a number of tiles, on, 0 or off; the height-tile block keeps the game's %u tiles",
                      env_name, kStockTiles);
    else if (c.stock)
        std::snprintf(b, sizeof b,
                      "[trackinfo] %s asks for no more than the game's %u tiles; the height-tile block is left as it is",
                      env_name, kStockTiles);
    else if (c.clamped)
        std::snprintf(b, sizeof b, "[trackinfo] %s is above %u; using %u tiles", env_name, kMax, kMax);
    else if (c.rounded)
        std::snprintf(b, sizeof b, "[trackinfo] %s rounded up to %u tiles (the sizes are 128 and the multiples of 256)", env_name,
                      c.tiles);
    else
        b[0] = 0;
    return b;
}

inline std::string block_line(uint32_t tiles)
{
    char b[400];
    std::snprintf(b, sizeof b,
                  "[trackinfo] height tiles: block of %u tiles (%.1f MiB) instead of the game's %u (%.1f MiB); a trackinfobin "
                  "with up to %u tiles loads whole and the game adds tiles up to %u",
                  tiles, double(block_bytes(tiles)) / 1048576.0, kStockTiles, double(kStockBytes) / 1048576.0, tiles, tiles);
    return b;
}

inline std::string copy_line(int64_t wanted, uint64_t copied, uint32_t tiles)
{
    char b[400];
    if (wanted > 0 && uint64_t(wanted) == copied)
        std::snprintf(b, sizeof b, "[trackinfo] height tiles: trackinfobin with %llu tiles loaded into the block of %u",
                      (unsigned long long)(copied / kTileBytes), tiles);
    else
        std::snprintf(b, sizeof b,
                      "[trackinfo] height tiles: the trackinfobin holds %lld bytes of tiles (%lld tiles) but the block has %u; "
                      "copied %llu bytes, the tiles past %u are missing and their cells read wrong heights - raise "
                      "SWOFTY_TRACKINFO_TILES or ship fewer tiles",
                      (long long)wanted, (long long)(wanted / (long long)kTileBytes), tiles, (unsigned long long)copied, tiles);
    return b;
}

}
