#pragma once
#include <algorithm>
#include <cstdint>
#include <string>
#include <vector>

namespace career::ops::my_team {

constexpr uint32_t kNoTeam = 0x3fff0000u;

inline bool same_key(uint32_t a, uint32_t b) { return ((a ^ b) & 0xffff00ffu) == 0; }

struct Row {
    uint32_t driver = 0;
    uint32_t team = kNoTeam;
    bool human = false;
};

struct Guard {
    uint32_t player_team = kNoTeam;
    bool has_player = false;
};

inline Guard guard_of(const std::vector<Row> &rows)
{
    Guard g;
    for (auto &r : rows)
        if (r.human && (r.team & 0xffff0000u) != kNoTeam) {
            g.player_team = r.team;
            g.has_player = true;
        }
    return g;
}

inline bool on_player_team(const Guard &g, const Row &r)
{
    return r.human || (g.has_player && (r.team & 0xffff0000u) != kNoTeam && same_key(r.team, g.player_team));
}

inline bool is_player_team(const Guard &g, uint32_t team)
{
    return g.has_player && (team & 0xffff0000u) != kNoTeam && same_key(team, g.player_team);
}

enum class Act { keep, retarget, drop };

struct Pending {
    uint32_t driver = 0;
    uint32_t team = kNoTeam;
    bool accepted = false;
};

struct Seated {
    uint32_t driver;
    uint32_t team;
};

inline Act move_act(const Pending &p, const std::vector<Seated> &seated, const std::vector<uint32_t> &released,
                    uint32_t &new_team)
{
    for (uint32_t d : released)
        if (same_key(d, p.driver))
            return Act::drop;
    for (auto &s : seated)
        if (same_key(s.driver, p.driver)) {
            if (same_key(s.team, p.team))
                return Act::keep;
            new_team = s.team;
            return Act::retarget;
        }
    return Act::keep;
}

inline Act quote_act(const Pending &p, const std::vector<Seated> &seated, const Guard &g)
{
    if (p.accepted)
        return Act::keep;
    for (auto &s : seated)
        if (same_key(s.driver, p.driver) && !is_player_team(g, s.team))
            return Act::drop;
    return Act::keep;
}

}
