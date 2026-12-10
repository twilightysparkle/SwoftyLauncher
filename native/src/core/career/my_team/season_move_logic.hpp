#pragma once

#include <cstddef>
#include <cstdint>
#include <vector>

// Whether a season-end driver move can land on a team (adopt.cpp; native/test/my_team_season_move_test.cpp). The game's
// pending driver moves pass builds a map of the teams that hold a race seat, and aborts with "key not found" when a
// move names a team that is not in it.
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

}
