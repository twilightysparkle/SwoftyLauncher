#pragma once

#include <swofty/json.hpp>

#include <cstdint>
#include <map>
#include <set>
#include <string>

namespace swofty_core::apply::content {

inline bool race_request(const std::string &text)
{
    if (text.empty())
        return false;
    const auto request = swofty::json::parse(text);
    return request["target"].as_string() == "room" && request["career_id"].is_null() &&
           (request["mode"].is_null() || request["mode"].as_string() == "race");
}

// The season document sends every scenario >= 31 as 31. At first join the guest can still have the
// stock entrant list, so it cannot reconstruct the host's choice from the list. Use only free ids
// below 31 in the room's generated rows. Saved ids and the host's lent ids stay unchanged.
using ScenarioIds = std::map<std::string, int64_t>;

inline ScenarioIds room_scenarios(const ScenarioIds &active, int64_t first, int64_t last)
{
    ScenarioIds changes;
    if (first <= 0 || first >= 31)
        return changes;
    std::set<int64_t> taken;
    for (auto &[key, id] : active)
        taken.insert(id);
    // Both peers visit package keys in the same order, regardless of registration order.
    for (auto &[key, id] : active) {
        if (id < 31)
            continue;
        while (first < 31 && taken.count(first))
            ++first;
        if (first >= 31 || first > last)
            break;
        changes.emplace(key, first++);
    }
    return changes;
}

}
