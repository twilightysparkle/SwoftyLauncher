#pragma once

#include <algorithm>
#include <cstdint>
#include <functional>
#include <map>
#include <set>
#include <string>
#include <vector>

#include "core/boxes/era/continue_pick.hpp"
#include "core/boxes/era/replay_pick.hpp"
#include "core/runtime/json.hpp"

namespace runtime::era {

// A replay recorded in someone else's room holds the host's team, vehicle and driver ids: the guest's game ran on
// them. The launcher keeps them with the time of each room start in registry/room-ids.json. Both installs count their
// ids from the same number, so such a replay can fit another season of the guest's: its ids are translated to the
// guest's own before any entrant list is compared with it.
constexpr int64_t ROOMS_VERSION = 1;
// A replay is written while its room's game runs. A start the launcher could not note ends no room, so a room's ids
// count for a day at most.
constexpr int64_t ROOM_LASTS_S = 24 * 60 * 60;

// A Windows file time (100 ns since 1601) in Unix seconds.
constexpr int64_t unix_seconds(uint64_t file_time) { return int64_t(file_time / 10000000) - 11644473600; }

// The ids of one room by record: `<addon>/<table>.<row>/<label>` for rows, `<registry>:<record>` for registry records.
struct RoomIds {
    std::map<std::string, int64_t> rows, registry;

    bool any() const { return !rows.empty() || !registry.empty(); }
};

inline RoomIds room_ids(const json::Value &set)
{
    RoomIds out;
    for (auto &[addon, rows] : set["rows"].o)
        for (auto &[row, id] : rows.o)
            out.rows[addon + "/" + row] = int64_t(id.num(-1));
    for (auto &[addon, records] : set["registry"].o)
        for (auto &[record, id] : records.o)
            out.registry[record] = int64_t(id.num(-1));
    return out;
}

// The host's ids of the room that ran at `at` (Unix seconds), none when no room did. A file of a newer launcher is not
// read: what its fields mean is not known here.
inline RoomIds room_at(const std::string &text, int64_t at)
{
    json::Value v;
    if (text.empty() || !json::parse(text, v) || v.type != json::Value::Obj || int64_t(v["version"].num()) != ROOMS_VERSION)
        return {};
    const auto &starts = v["starts"].a;
    for (size_t i = starts.size(); i-- > 0;) {
        const int64_t began = int64_t(starts[i]["at"].num(-1)), set = int64_t(starts[i]["set"].num(-1));
        if (began < 0 || began > at)
            continue;
        const auto &sets = v["sets"].a;
        if (at - began > ROOM_LASTS_S || set < 0 || size_t(set) >= sets.size())
            return {};
        return room_ids(sets[size_t(set)]);
    }
    return {};
}

// The ids row-ids.json keeps for this install's added rows, by `<addon>/<table>.<row>/<label>`.
inline std::map<std::string, int64_t> kept_rows(const std::string &text)
{
    std::map<std::string, int64_t> out;
    json::Value v;
    if (text.empty() || !json::parse(text, v) || v.type != json::Value::Obj)
        return out;
    for (auto &[row, kept] : v["rows"].o)
        out[row] = int64_t(kept["id"].num(-1));
    return out;
}

// The host's ids to this install's, for the three tables a session entrant names. A team of the room this install has
// no id for is in `unknown`.
struct RoomMap {
    IdAliases ids;
    std::set<uint16_t> unknown;

    bool any() const { return ids.any() || !unknown.empty(); }
    bool holds(uint16_t team) const { return ids.teams.count(team) || unknown.count(team); }
};

using RegistryId = std::function<int64_t(const std::string &registry, const std::string &record)>;

inline RoomMap room_map(const RoomIds &host, const std::map<std::string, int64_t> &rows, const RegistryId &own)
{
    RoomMap out;
    auto add = [&](int table, int64_t from, int64_t to) {
        if (from <= 0 || from >= NO_TEAM)
            return;
        std::map<uint16_t, uint16_t> &into = table == 0 ? out.ids.teams : table == 1 ? out.ids.vehicles : out.ids.drivers;
        if (to > 0 && to < NO_TEAM)
            into[uint16_t(from)] = uint16_t(to);
        else if (table == 0)
            out.unknown.insert(uint16_t(from));
    };
    static constexpr const char *ROWS[] = {"entrants.teams.team", "entrants.vehicles.vehicle", "entrants.drivers.driver"};
    static constexpr const char *RECORDS[] = {"team.identity", "vehicle", "driver.identity"};
    for (auto &[row, id] : host.rows) {
        const size_t a = row.find('/'), b = a == std::string::npos ? a : row.find('/', a + 1);
        if (b == std::string::npos)
            continue;
        const std::string table = row.substr(a + 1, b - a - 1);
        for (int t = 0; t < 3; ++t)
            if (table == ROWS[t]) {
                auto kept = rows.find(row);
                add(t, id, kept == rows.end() ? -1 : kept->second);
            }
    }
    for (auto &[key, id] : host.registry) {
        const size_t colon = key.find(':');
        if (colon == std::string::npos)
            continue;
        const std::string registry = key.substr(0, colon);
        for (int t = 0; t < 3; ++t)
            if (registry == RECORDS[t])
                add(t, id, own(registry, key.substr(colon + 1)));
    }
    for (uint16_t team : out.unknown)
        out.ids.teams.erase(team);
    return out;
}

enum class RoomReplay {
    no,      // none of its teams is the room's, or some are and this install has no id for one of those
    partly,  // some are, such as a grid the game's own teams race in as well
    yes,     // all are
    unknown, // all are, and this install has no id for one of them
};

inline RoomReplay room_replay(const RoomMap &map, const std::vector<uint16_t> &teams)
{
    size_t room = 0, unknown = 0;
    const std::vector<uint16_t> all = distinct_teams(teams);
    for (uint16_t team : all) {
        room += map.holds(team);
        unknown += map.unknown.count(team);
    }
    if (!room)
        return RoomReplay::no;
    if (room < all.size())
        return unknown ? RoomReplay::no : RoomReplay::partly;
    return unknown ? RoomReplay::unknown : RoomReplay::yes;
}

inline ReplayIds to_own_ids(const RoomMap &map, ReplayIds replay)
{
    for (uint16_t &t : replay.teams)
        t = alias_of(map.ids.teams, t);
    for (uint16_t &v : replay.vehicles)
        v = alias_of(map.ids.vehicles, v);
    for (uint16_t &d : replay.drivers)
        d = alias_of(map.ids.drivers, d);
    return replay;
}

struct RoomPick {
    ReplayPick pick;
    // The entrants take this install's ids before the session loads.
    bool translate = false;
    // The replay is the room's, and none of this install's lists holds it. Its ids may fit another season's list here,
    // so it is not compared as it is.
    bool refuse = false;
};

inline RoomPick room_replay_list(const std::vector<ReplayList> &lists, const ReplayIds &replay, const std::string &setup_mode,
                                 const RoomMap &map, const ReplayIds *selected = nullptr)
{
    RoomPick out;
    const RoomReplay kind = room_replay(map, replay.teams);
    if (kind == RoomReplay::yes || kind == RoomReplay::partly) {
        const ReplayIds own = to_own_ids(map, replay);
        out.pick = replay_list(lists, own, setup_mode, selected);
        out.translate = out.pick.index >= 0 || (selected && std::get<0>(replay_fit(own, *selected)));
    }
    if (out.translate)
        return out;
    out.refuse = kind == RoomReplay::yes || kind == RoomReplay::unknown;
    if (!out.refuse)
        out.pick = replay_list(lists, replay, setup_mode, selected);
    else if (kind == RoomReplay::unknown)
        out.pick.line = "it was recorded in another player's room, and this install has never had the season of its teams (" +
                        team_text(distinct_teams(replay.teams)) + " there)";
    else
        out.pick.line += "; it was recorded in another player's room, where they were " + team_text(distinct_teams(replay.teams));
    return out;
}

}
