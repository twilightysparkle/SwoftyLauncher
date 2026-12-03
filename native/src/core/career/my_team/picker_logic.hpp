#pragma once

#include "core/runtime/json.hpp"

#include <cstdint>
#include <string>

// The team picker's naming rule (picker.cpp), apart from the game so the host test can run it: the picked team's label
// and name for my_team.team_picked come from the live label table and the game's text for the team's display name, and
// else from the season grid (grid_teams JSON) entry with the team's stat id. A name is never a placeholder such as
// "?(7)" and never the bare label when a real name exists.
namespace career::my_team::picker_logic {

struct Named {
    std::string label, name;
};

inline bool placeholder(const std::string &s) { return s.empty() || s[0] == '?'; }

inline Named grid_entry(const std::string &grid_json, uint32_t stat)
{
    json::Value v;
    if (!json::parse(grid_json, v) || v.type != json::Value::Arr)
        return {};
    for (auto &t : v.a)
        if (t.type == json::Value::Obj && t["team"].type == json::Value::Num && uint32_t(t["team"].num()) == stat)
            return {t["label"].str(), t["name"].str()};
    return {};
}

inline Named picked(const Named &live, const Named &grid)
{
    Named out;
    out.label = !placeholder(live.label) ? live.label : !placeholder(grid.label) ? grid.label : std::string();
    auto real = [&](const std::string &s) { return !placeholder(s) && s != out.label; };
    out.name = real(live.name) ? live.name : real(grid.name) ? grid.name : out.label;
    return out;
}

}
