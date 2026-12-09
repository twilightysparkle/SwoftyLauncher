#pragma once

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

inline bool skip(const std::vector<Row> &rows, uint32_t team_key)
{
    uint32_t team = team_of(team_key);
    return team != NO_TEAM && !rows.empty() && !has_race_seat(rows, team);
}

}
