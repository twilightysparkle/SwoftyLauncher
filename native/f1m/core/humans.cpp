#include "humans.hpp"
#include "crash.hpp"

#include <algorithm>
#include <cstring>

#include <swofty/json.hpp>

namespace f1m::humans {

uint8_t decision_type(std::string_view name)
{
    static const std::map<std::string_view, uint8_t> types = {
        {"contract", 1}, {"seats", 1}, {"staff", 1}, {"parts", 7}, {"vote", 11}, {"sponsors", 10}, {"budget", 9}, {"spending", 8},
    };
    auto it = types.find(name);
    return it == types.end() ? 0 : it->second;
}

std::vector<Action> actions(Platform &p, uintptr_t manager)
{
    std::vector<Action> out;
    uintptr_t data = 0;
    int32_t num = 0;
    if (!manager || !p.get(manager + MANAGER_ACTIONS, &data) || !p.get(manager + MANAGER_ACTIONS + 8, &num) || !data ||
        num <= 0 || static_cast<size_t>(num) > MAX_ACTIONS)
        return out;
    for (int32_t i = 0; i < num; i++) {
        Action a;
        uintptr_t decision = 0;
        if (!p.get(data + static_cast<uintptr_t>(i) * SHARED_PTR, &a.object) ||
            !p.get(data + static_cast<uintptr_t>(i) * SHARED_PTR + 8, &a.controller) || !a.object ||
            !p.get(a.object + ACTION_DECISION, &decision) || !decision || !p.get(decision + DECISION_TYPE, &a.type))
            return {};
        out.push_back(a);
    }
    return out;
}

bool score_keys(Platform &p, uintptr_t action, std::vector<int64_t> *keys)
{
    keys->clear();
    uintptr_t map = action + ACTION_SCORES, elements = 0, secondary = 0;
    int32_t num = 0, num_bits = 0;
    if (!p.get(map + MAP_DATA, &elements) || !p.get(map + MAP_NUM, &num) || !p.get(map + MAP_SECONDARY_BITS, &secondary) ||
        !p.get(map + MAP_NUM_BITS, &num_bits))
        return false;
    if (num == 0)
        return true;
    if (!elements || num < 0 || static_cast<size_t>(num) > MAX_SCORE_TEAMS || num_bits < num ||
        (!secondary && static_cast<size_t>(num) > INLINE_BITS))
        return false;
    uintptr_t bits = secondary ? secondary : map + MAP_INLINE_BITS;
    for (int32_t i = 0; i < num; i++) {
        uint32_t word = 0;
        int64_t key = 0;
        if (!p.get(bits + static_cast<uintptr_t>(i / 32) * 4, &word))
            return false;
        if (!((word >> (i % 32)) & 1))
            continue;
        if (!p.get(elements + static_cast<uintptr_t>(i) * SCORE_ELEMENT, &key) || key < 0 || key > MAX_TEAM_ID) {
            keys->clear();
            return false;
        }
        keys->push_back(key);
    }
    return true;
}

Pruned prune_teams(Platform &p, uintptr_t manager, const std::set<int64_t> &humans)
{
    crash::Writing writing("career teams");
    Pruned out;
    uintptr_t data = 0;
    int32_t num = 0, max = 0;
    if (!manager || !p.get(manager + MANAGER_TEAMS, &data) || !p.get(manager + MANAGER_TEAMS + 8, &num) ||
        !p.get(manager + MANAGER_TEAMS + 12, &max) || !data || num <= 0 || num > max || max > MAX_AI_TEAMS)
        return out;
    std::vector<int64_t> teams(static_cast<size_t>(num));
    if (!p.read(data, teams.data(), teams.size() * sizeof(int64_t)))
        return out;
    std::vector<int64_t> kept;
    for (int64_t t : teams) {
        if (t < 0 || t > MAX_TEAM_ID) {
            out.removed.clear();
            return out;
        }
        if (humans.count(t))
            out.removed.push_back(t);
        else
            kept.push_back(t);
    }
    out.read = true;
    if (out.removed.empty())
        return out;
    int32_t left = static_cast<int32_t>(kept.size());
    if (!kept.empty() && !p.write(data, kept.data(), kept.size() * sizeof(int64_t))) {
        out.read = false;
        out.removed.clear();
        return out;
    }
    if (!p.put(manager + MANAGER_TEAMS + 8, left)) {
        out.read = false;
        out.removed.clear();
    }
    return out;
}

Handback handback(Platform &p, const Rows &rows, uintptr_t manager, int64_t team, uint8_t type, int32_t day)
{
    crash::Writing writing("career teams");
    Handback h;
    if (!rows.set_actions || !rows.process || !rows.malloc || !rows.free) {
        h.refused = "the game's action rows are not resolved";
        return h;
    }
    std::vector<Action> kept;
    for (const auto &a : actions(p, manager))
        if (a.type == type)
            kept.push_back(a);
    if (kept.empty()) {
        h.refused = "the game has no action of that decision to hand back";
        return h;
    }
    for (const auto &a : kept) {
        std::vector<int64_t> keys;
        if (!score_keys(p, a.object, &keys)) {
            h.refused = "an action's score map does not read";
            return h;
        }
        if (std::find(keys.begin(), keys.end(), team) == keys.end()) {
            h.refused = "the action has no score entry for team " + std::to_string(team) + " (the game's score would fault)";
            return h;
        }
    }
    uintptr_t buffer = 0;
    if (!p.call(rows.malloc, kept.size() * SHARED_PTR, 8, 0, &buffer) || !buffer) {
        h.refused = "no memory for the action list";
        return h;
    }
    std::vector<uintptr_t> raw;
    for (const auto &a : kept) {
        raw.push_back(a.object);
        raw.push_back(a.controller);
    }
    struct Array {
        uintptr_t data;
        int32_t num, max;
    } arr{buffer, static_cast<int32_t>(kept.size()), static_cast<int32_t>(kept.size())};
    uintptr_t ctx[2] = {manager, reinterpret_cast<uintptr_t>(&arr)};
    uintptr_t run[2] = {manager, static_cast<uintptr_t>(static_cast<int64_t>(day))};
    uintptr_t ret = 0;
    bool wrote = p.write(buffer, raw.data(), raw.size() * sizeof(uintptr_t));
    bool set = wrote && p.call(rows.set_actions, reinterpret_cast<uintptr_t>(ctx), static_cast<uintptr_t>(team), 0, &ret);
    bool ran = set && p.call(rows.process, reinterpret_cast<uintptr_t>(run), static_cast<uintptr_t>(team), 0, &ret);
    p.call(rows.free, buffer, 0, 0, &ret);
    if (!ran) {
        h.refused = !wrote ? "the action list could not be written"
                    : !set ? "the game's SetTeamActions faulted"
                           : "the game's ProcessTeamActions faulted";
        return h;
    }
    h.actions = kept.size();
    return h;
}

std::string audit_json(Platform &p, uintptr_t manager, const std::vector<int64_t> &teams)
{
    using swofty::json::Array;
    using swofty::json::Object;
    using swofty::json::Value;
    Object o;
    o["manager"] = static_cast<int64_t>(manager);
    auto list = actions(p, manager);
    o["actions"] = static_cast<int64_t>(list.size());
    std::map<std::string, int64_t> type_counts;
    Object types, per_team;
    std::map<int64_t, std::pair<int64_t, int64_t>> scored;
    Array first_keys;
    int64_t unreadable = 0;
    for (size_t i = 0; i < list.size(); i++) {
        type_counts[std::to_string(list[i].type)]++;
        std::vector<int64_t> keys;
        if (!score_keys(p, list[i].object, &keys)) {
            unreadable++;
            continue;
        }
        if (first_keys.empty())
            for (auto k : keys)
                first_keys.emplace_back(k);
        for (auto team : teams) {
            scored[team].second++;
            if (std::find(keys.begin(), keys.end(), team) != keys.end())
                scored[team].first++;
        }
    }
    for (const auto &[team, c] : scored) {
        Object e;
        e["scored"] = c.first;
        e["of"] = c.second;
        per_team[std::to_string(team)] = Value(std::move(e));
    }
    for (const auto &[t, n] : type_counts)
        types[t] = n;
    o["types"] = Value(std::move(types));
    o["teams"] = Value(std::move(per_team));
    o["keys"] = Value(std::move(first_keys));
    o["unreadable"] = unreadable;
    return swofty::json::dump(Value(std::move(o)));
}

} // namespace f1m::humans
