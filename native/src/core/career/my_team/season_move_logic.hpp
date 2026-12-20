#pragma once

#include <cstddef>
#include <cstdint>
#include <vector>

// Whether a season-end driver move can land on a team (adopt.cpp; native/test/my_team_season_move_test.cpp). The game's
// pending driver moves pass builds a map of the teams that hold a race seat, and aborts with "key not found" when a
// move names a team that is not in it. The guard reads that map itself; the entrant rows are its fallback when the map
// doesn't read.
namespace career::my_team::season_move_logic {

constexpr uint32_t NO_TEAM = 0x3fff;
constexpr int NO_POSITION = -1;
constexpr int LAST_RACE_POSITION = 1;

struct Row {
    uint32_t team = NO_TEAM;
    int position = NO_POSITION;
};

inline uint32_t team_of(uint32_t key) { return key >> 16; }

inline bool race_seat(const Row &r)
{
    return r.team != NO_TEAM && (r.position == NO_POSITION || r.position <= LAST_RACE_POSITION);
}

inline bool has_race_seat(const std::vector<Row> &rows, uint32_t team)
{
    for (const Row &r : rows)
        if (race_seat(r) && r.team == team)
            return true;
    return false;
}

inline bool any_race_seat(const std::vector<Row> &rows)
{
    for (const Row &r : rows)
        if (race_seat(r))
            return true;
    return false;
}

// A season change's moves pass calls the slot assignment once per move, on one context, in a quick run. Whether its
// entrant rows are the seat table is decided at the pass's first call and held for the whole pass: a pass that starts
// with no team seated (the game released every driver before its moves) never skips, though its own moves seat teams
// as it goes.
struct Pass {
    uintptr_t ctx = 0;
    uint64_t last_ms = 0;
    bool started = false;
    bool table = false;
};

constexpr uint64_t PASS_GAP_MS = 5000;

inline bool begins(const Pass &p, uintptr_t ctx, uint64_t now_ms)
{
    return !p.started || ctx != p.ctx || now_ms < p.last_ms || now_ms - p.last_ms > PASS_GAP_MS;
}

inline bool table_for(Pass &p, uintptr_t ctx, uint64_t now_ms, const std::vector<Row> &rows, bool &began)
{
    began = begins(p, ctx, now_ms);
    if (began) {
        p.ctx = ctx;
        p.started = true;
        p.table = any_race_seat(rows);
    }
    p.last_ms = now_ms;
    return p.table;
}

inline bool skip(const std::vector<Row> &rows, uint32_t team_key)
{
    uint32_t team = team_of(team_key);
    return team != NO_TEAM && any_race_seat(rows) && !has_race_seat(rows, team);
}

inline bool starts(Pass &p, uintptr_t ctx, uint64_t now_ms)
{
    bool began = begins(p, ctx, now_ms);
    if (began) {
        p.ctx = ctx;
        p.started = true;
    }
    p.last_ms = now_ms;
    return began;
}

// The moves pass's context starts with a pointer to its seat map, the robin-hood flat map the slot assignment looks the
// move's team up in. Its key is 16 bits: the team id in the low 14 and the team key's two low bits on top. A team that
// is not in it ends the game with "key not found" (the abort call at Career_Assign_EntrantTeamSlot +0x3a1). The map
// holds the hash multiplier at +0x10, the buckets at +0x18, one info byte per bucket at +0x20 right after the last
// bucket (0 for an empty one), the element count at +0x28 and the mask at +0x30; each 0x30-byte bucket starts with its
// key. An empty map points both arrays at its own mask.
constexpr uintptr_t MOVES_CONTEXT_MAP = 0, MAP_BUCKETS = 0x18, MAP_INFO = 0x20, MAP_COUNT = 0x28, MAP_MASK = 0x30;
constexpr size_t MAP_BUCKET = 0x30, MAX_MAP_BUCKETS = 4096;

inline uint16_t map_key(uint32_t team_key) { return static_cast<uint16_t>((team_key << 14) | (team_key >> 16)); }

inline uint32_t team_key_of(uint16_t map_key) { return (uint32_t(map_key & NO_TEAM) << 16) | (map_key >> 14); }

// Walks a robin-hood map laid out as the seat map's header (buckets at +0x18, info bytes at +0x20 right after the last
// bucket, element count at +0x28, mask at +0x30) and gives the address of every occupied bucket, whatever the bucket's
// size. False when the map doesn't read as one.
template <class Read> bool occupied_buckets(uintptr_t map, size_t stride, Read &&read, std::vector<uintptr_t> &at)
{
    at.clear();
    uintptr_t buckets = 0, info = 0;
    uint64_t count = 0, mask = 0;
    if (!map || !read(map + MAP_BUCKETS, &buckets, sizeof buckets) || !read(map + MAP_INFO, &info, sizeof info) ||
        !read(map + MAP_COUNT, &count, sizeof count) || !read(map + MAP_MASK, &mask, sizeof mask) || !buckets)
        return false;
    if (info == buckets)
        return count == 0 && info == map + MAP_MASK;
    if (info < buckets || (info - buckets) % stride)
        return false;
    size_t n = (info - buckets) / stride;
    if (n > MAX_MAP_BUCKETS || mask >= n || count > n)
        return false;
    std::vector<uint8_t> used(n);
    if (!read(info, used.data(), n))
        return false;
    for (size_t i = 0; i < n; ++i)
        if (used[i])
            at.push_back(buckets + i * stride);
    return at.size() == count;
}

// Reads the seat map's keys through read(address, destination, size), which returns false for memory it can't read.
// False when the map doesn't read as one: then nothing is known about the teams it holds.
template <class Read> bool seat_keys(uintptr_t map, Read &&read, std::vector<uint16_t> &keys)
{
    keys.clear();
    std::vector<uintptr_t> at;
    if (!occupied_buckets(map, MAP_BUCKET, read, at))
        return false;
    for (uintptr_t bucket : at) {
        uint16_t key = 0;
        if (!read(bucket, &key, sizeof key))
            return false;
        keys.push_back(key);
    }
    return true;
}

// The component's reserve drivers, a robin-hood map from a team's map key to the vector of its reserves' u16 driver
// keys (m_reserveDrivers, header at component +0x838, 0x28-byte buckets: key at +0, the vector's begin at +0x10 and end
// at +0x18). After the moves, the pending driver moves pass looks every reserve team up in the seat map and ends the game
// with "key not found" for a team that is not on it, before it creates that team's reserve contracts.
constexpr uintptr_t RESERVE_MAP = 0x838, RESERVE_VECTOR_BEGIN = 0x10, RESERVE_VECTOR_END = 0x18;
constexpr size_t RESERVE_BUCKET = 0x28;

struct Reserves {
    uintptr_t bucket = 0;
    uint16_t team = 0;
    uintptr_t begin = 0;
    uintptr_t end = 0;
};

template <class Read> bool reserve_teams(uintptr_t component, Read &&read, std::vector<Reserves> &teams)
{
    teams.clear();
    std::vector<uintptr_t> at;
    if (!occupied_buckets(component + RESERVE_MAP, RESERVE_BUCKET, read, at))
        return false;
    for (uintptr_t bucket : at) {
        Reserves r;
        r.bucket = bucket;
        if (!read(bucket, &r.team, sizeof r.team) || !read(bucket + RESERVE_VECTOR_BEGIN, &r.begin, sizeof r.begin) ||
            !read(bucket + RESERVE_VECTOR_END, &r.end, sizeof r.end) || r.end < r.begin || (r.end - r.begin) % sizeof(uint16_t))
            return false;
        teams.push_back(r);
    }
    return true;
}

inline bool in_map(const std::vector<uint16_t> &keys, uint32_t team_key)
{
    uint16_t k = map_key(team_key);
    for (uint16_t key : keys)
        if (key == k)
            return true;
    return false;
}

inline bool skip_by_map(const std::vector<uint16_t> &keys, uint32_t team_key)
{
    return team_of(team_key) != NO_TEAM && !in_map(keys, team_key);
}

// The game releases every entrant to no team before the moves (team 0x3fff), then seats them through the slot
// assignment. After the moves it walks the teams that still have an open seat and, when an entrant is left without a
// team, looks each such team up in the seat map: a team that is not in it ends the game with "key not found" at
// Career_Process_PendingDriverMoves +0x4cba (the abort of the 2017 to 2018 Cadillac career). A mover whose team is not
// in the map, or a reserve of such a team, must therefore still be seated, as a reserve of a team that is in the map.
// The bucket's seat count byte (+8) decides whether the assignment gives a race seat (below 2) or none; raising it to 2
// for the call and putting it back afterwards seats the entrant as a reserve and leaves the team's seats to its own moves.
constexpr size_t BUCKET_SEATS = 8;
constexpr uint8_t SEATS_FULL = 2;

inline uint8_t parked_seats(uint8_t seats) { return seats < SEATS_FULL ? SEATS_FULL : seats; }

inline bool park_key(const std::vector<uint16_t> &keys, uint16_t avoid, uint16_t &out)
{
    for (uint16_t key : keys)
        if (key != avoid && key != NO_TEAM) {
            out = key;
            return true;
        }
    for (uint16_t key : keys)
        if (key != NO_TEAM) {
            out = key;
            return true;
        }
    return false;
}

enum class Route { go, park, skip };

inline Route route(const std::vector<uint16_t> &keys, uint32_t team_key, bool has_entrant)
{
    if (!skip_by_map(keys, team_key))
        return Route::go;
    return has_entrant ? Route::park : Route::skip;
}

inline uint32_t driver_stat(uint32_t driver_key) { return driver_key >> 16; }

// The pass copies the entrants before the moves and, after them, looks the team of every copied entrant up in the map of
// the teams that hold an entrant by then (Career_Process_PendingDriverMoves +0x4cc6, the same abort as the seat map's,
// the 2017 to 2018 Cadillac career of report 10137). A team with only reserves is never seated by the moves, so it
// must hold no entrant when the pass starts: its entrants are released first and the pass seats them elsewhere.
inline std::vector<size_t> seatless_rows(const std::vector<Row> &rows)
{
    std::vector<size_t> out;
    for (size_t i = 0; i < rows.size(); ++i)
        if (rows[i].team != NO_TEAM && !has_race_seat(rows, rows[i].team))
            out.push_back(i);
    return out;
}

inline bool strands_reserves(const std::vector<uint16_t> &seat_keys, const Reserves &r)
{
    if (r.end == r.begin || r.team == NO_TEAM)
        return false;
    for (uint16_t key : seat_keys)
        if (key == r.team)
            return false;
    return true;
}

}
