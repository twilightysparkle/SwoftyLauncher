#pragma once

#include "core/apply/tracks/base.hpp"

#include <swofty/json.hpp>

#include <algorithm>
#include <string>
#include <string_view>
#include <vector>

// The launcher reads the game's race director once per build. Each section holds
// the unmodified stock XML up to a series' first circuit, followed by the shots
// for that series. Bind currentTrack here, after the track pool and dormant
// slots have been resolved. A row absent from this list gets no shots.
namespace swofty_core::apply::tracks {

inline constexpr const char *BROADCAST_PLAN = "registry/track-intros.json";

struct Broadcast {
    std::string xml;
    std::size_t count = 0;
    std::vector<std::string> lines;
};

// A rejected clip, a Time Trial background or an omitted track has no race
// shots. In those cases the game's menu fields must stay untouched as well.
inline bool has_intro(const swofty::json::Value &plan, const std::string &id, const std::string &code)
{
    const auto &sections = plan["sections"];
    if (plan["version"].as_int() != 1 || !sections.is_array() || !plan["tail"].is_string())
        return false;
    for (std::size_t i = 0; i < sections.size(); ++i) {
        const auto &shots = sections[i]["tracks"][id];
        if (shots["code"].as_string() == code && !shots["actions"].as_string().empty())
            return true;
    }
    return false;
}

inline Broadcast race_broadcast(const Base &base, const swofty::json::Value &plan)
{
    Broadcast out;
    const auto &sections = plan["sections"];
    if (plan["version"].as_int() != 1 || !sections.is_array() || !plan["tail"].is_string())
        return out;
    for (std::size_t i = 0; i < sections.size(); ++i) {
        const auto &s = sections[i];
        if (!s["stock"].is_string() || !s["tracks"].is_object() || !s["occupied"].is_array())
            return {};
        const auto &stock = s["occupied"];
        for (std::size_t j = 0; j < stock.size(); ++j)
            if (!stock[j].is_int())
                return {};
        out.xml += s["stock"].as_string();
        for (auto &t : base.tracks) {
            if (t.kind == Kind::stock)
                continue;
            const auto &shots = s["tracks"][t.id];
            if (!shots.is_object() || shots["code"].as_string() != t.code || shots["actions"].as_string().empty())
                continue;
            auto same = [&](const BaseTrack &b) { return b.stat_id == t.stat_id; };
            if (t.stat_id < 0 || t.stat_id >= 255 || std::count_if(base.tracks.begin(), base.tracks.end(), same) != 1) {
                out.lines.push_back(t.id + ": no unique currentTrack for the race intro");
                continue;
            }
            bool taken = false;
            for (std::size_t j = 0; j < stock.size(); ++j)
                taken |= stock[j].as_int(-1) == t.stat_id;
            if (taken) {
                out.lines.push_back(t.id + ": the race intro already has this currentTrack");
                continue;
            }
            const std::string stat = std::to_string(t.stat_id);
            out.xml += R"(<ConditionGroup numConditions="1" name="SW_)" + stat +
                       R"(" enabled="True">)"
                       R"(<Condition name=""><Operator type="Equal"/><Functor type="Function" name="currentTrack"/>)"
                       R"(<Functor type="Value" name=")" +
                       stat + R"(" value=")" + stat + R"("/></Condition>)";
            out.xml += shots["actions"].as_string();
            out.xml += "</ConditionGroup>";
            ++out.count;
        }
    }
    out.xml += plan["tail"].as_string();
    return out;
}

}
