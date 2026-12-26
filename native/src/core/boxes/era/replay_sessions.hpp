#pragma once

#include <algorithm>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

#include "core/boxes/era/continue_pick.hpp"
#include "core/boxes/era/replay_rooms.hpp"
#include "core/boxes/era/session_trace.hpp"
#include "core/boxes/era/time_trial.hpp"

namespace runtime::era {

// A replay fills two kinds of entrant lists: the setup manager's (+0x2e0) and the one of each session of its weekend
// (Session +0x20). The game builds the cars and sets up the AI from the current session's list, and leaves out an
// entrant whose vehicle id its table has no vehicle for. The cars that are missing then are not checked for by what the
// replay restores next, so ids mapped in the manager's list only end in a crash.
constexpr size_t SETUP_ENTRANTS_SYSTEM = 0xf78;
constexpr size_t SETUP_CHAMPIONSHIP = 0x1058;
constexpr size_t CHAMP_SEASONS_BEGIN = 0x548, CHAMP_SEASONS_END = 0x550, CHAMP_SEASON = 0x560;
constexpr size_t CHAMP_SEASON_ENTRY = 0x10, CHAMP_SEASON_ENTRY_SEASON = 0x8;
constexpr size_t SEASON_ROUNDS_BEGIN = 0x288, SEASON_ROUNDS_END = 0x290, SEASON_ROUND = 0x2a0;
constexpr size_t ROUND_SESSIONS_BEGIN = 0x220, ROUND_SESSIONS_END = 0x228, ROUND_SESSION = 0x238;
constexpr size_t SESSION_RECORD = 0xa0, SESSION_ENTRANTS_BEGIN = 0x20, SESSION_ENTRANTS_END = 0x28;
constexpr size_t MAX_ROUND_SESSIONS = 64, MAX_SEASON_ROUNDS = 1024;

// An id's kind is the byte two before it. Kind 0 names a row of this install's database; the user made (1) and network
// (2) rows come with the replay and keep its ids.
constexpr size_t KIND_BEFORE_ID = 2;
constexpr uint8_t KIND_DATABASE = 0;
constexpr size_t SYSTEM_VEHICLES = 0x328, TABLE_BEGIN = 0x8, TABLE_END = 0x10, TABLE_SLOT = 0x10, TABLE_SLOT_ROW = 0x8;

using EntrantSpan = std::pair<uintptr_t, uintptr_t>;

struct ReplaySessions {
    std::vector<EntrantSpan> lists;
    size_t current = 0;
    // Why there are none.
    std::string why;

    EntrantSpan now() const { return current < lists.size() ? lists[current] : EntrantSpan{}; }
};

// read(at, value) copies the value at `at` and tells whether it could.
template <class Read> ReplaySessions replay_sessions(uintptr_t setup, Read &&read)
{
    ReplaySessions out;
    auto none = [&](const char *why) {
        out.lists.clear();
        out.why = why;
        return out;
    };
    uintptr_t champ = 0, begin = 0, end = 0, season = 0, round = 0;
    uint32_t index = 0;
    if (!setup || !read(setup + SETUP_CHAMPIONSHIP, champ) || !champ)
        return none("no championship");
    if (!read(champ + CHAMP_SEASONS_BEGIN, begin) || !read(champ + CHAMP_SEASONS_END, end) ||
        !read(champ + CHAMP_SEASON, index) || !begin || end < begin || index >= (end - begin) / CHAMP_SEASON_ENTRY ||
        !read(begin + index * CHAMP_SEASON_ENTRY + CHAMP_SEASON_ENTRY_SEASON, season) || !season)
        return none("no current season");
    if (!read(season + SEASON_ROUNDS_BEGIN, begin) || !read(season + SEASON_ROUNDS_END, end) ||
        !read(season + SEASON_ROUND, index) || !begin || end < begin || (end - begin) / sizeof(uintptr_t) > MAX_SEASON_ROUNDS ||
        index >= (end - begin) / sizeof(uintptr_t) || !read(begin + index * sizeof(uintptr_t), round) || !round)
        return none("no current weekend");
    if (!read(round + ROUND_SESSIONS_BEGIN, begin) || !read(round + ROUND_SESSIONS_END, end) ||
        !read(round + ROUND_SESSION, index) || !begin || end < begin || (end - begin) % SESSION_RECORD ||
        (end - begin) / SESSION_RECORD > MAX_ROUND_SESSIONS || index >= (end - begin) / SESSION_RECORD)
        return none("no current session");
    for (uintptr_t at = begin; at < end; at += SESSION_RECORD) {
        EntrantSpan list;
        if (!read(at + SESSION_ENTRANTS_BEGIN, list.first) || !read(at + SESSION_ENTRANTS_END, list.second) ||
            (list.first && entrant_count(list.first, list.second) < 0))
            return none("a session's entrant list does not read as one");
        out.lists.push_back(list);
    }
    out.current = index;
    return out;
}

// The database ids at `field` of a list's entrants.
template <class Read> std::vector<uint16_t> database_ids(EntrantSpan list, size_t field, Read &&read)
{
    std::vector<uint16_t> out;
    for (int64_t i = 0, n = entrant_count(list.first, list.second); i < n; ++i) {
        const uintptr_t at = list.first + size_t(i) * ENTRANT_RECORD + field;
        uint8_t kind = 0xff;
        uint16_t id = 0;
        if (read(at - KIND_BEFORE_ID, kind) && kind == KIND_DATABASE && read(at, id) && id != NO_TEAM)
            out.push_back(id);
    }
    return out;
}

// Whether a session's list came with the replay whose manager list has `teams`: it names no team but those and the
// ones the ids are mapped for. Anything else is left as it is.
inline bool replays_own(const std::vector<uint16_t> &list, const std::vector<uint16_t> &teams, const IdAliases &ids)
{
    return std::all_of(list.begin(), list.end(), [&](uint16_t t) {
        return !t || ids.teams.count(t) || std::find(teams.begin(), teams.end(), t) != teams.end();
    });
}

template <class Read, class Write> uint32_t map_database_ids(EntrantSpan list, const IdAliases &ids, Read &&read, Write &&write)
{
    uint32_t changed = 0;
    const std::pair<size_t, const std::map<uint16_t, uint16_t> *> fields[] = {
        {ENTRANT_TEAM, &ids.teams}, {ENTRANT_VEHICLE_ID, &ids.vehicles}, {ENTRANT_DRIVER, &ids.drivers}};
    for (int64_t i = 0, n = entrant_count(list.first, list.second); i < n; ++i)
        for (auto &[field, map] : fields) {
            const uintptr_t at = list.first + size_t(i) * ENTRANT_RECORD + field;
            uint8_t kind = 0xff;
            uint16_t id = 0;
            if (!read(at - KIND_BEFORE_ID, kind) || kind != KIND_DATABASE || !read(at, id))
                continue;
            const uint16_t now = alias_of(*map, id);
            if (now != id && write(at, now))
                ++changed;
        }
    return changed;
}

struct MappedSessions {
    size_t lists = 0, entrants = 0, left = 0;
    uint32_t ids = 0;
};

// Maps every session list once: the maps chain (500 to 502, 502 to 504), so a second pass would name another car.
// `teams` are the manager list's before it was mapped, `manager` that list, which is not touched here.
template <class Read, class Write>
MappedSessions map_sessions(const ReplaySessions &sessions, const std::vector<uint16_t> &teams, EntrantSpan manager,
                            const IdAliases &ids, Read &&read, Write &&write)
{
    MappedSessions out;
    std::vector<uintptr_t> done{manager.first};
    for (const EntrantSpan &list : sessions.lists) {
        if (entrant_count(list.first, list.second) <= 0 || std::find(done.begin(), done.end(), list.first) != done.end())
            continue;
        done.push_back(list.first);
        if (!replays_own(database_ids(list, ENTRANT_TEAM, read), teams, ids)) {
            ++out.left;
            continue;
        }
        ++out.lists;
        out.entrants += size_t(entrant_count(list.first, list.second));
        out.ids += map_database_ids(list, ids, read, write);
    }
    return out;
}

struct VehicleCheck {
    // The table reads as one that holds vehicles; without it nothing is known.
    bool known = false;
    size_t entrants = 0, missing = 0;
    std::string ids;

    bool stops() const { return known && missing != 0; }
};

// The entrants the game would build no car for, by its own lookup. `ids` is what the list is still to be mapped with.
template <class Read> VehicleCheck missing_vehicles(uintptr_t setup, EntrantSpan list, const IdAliases *ids, Read &&read)
{
    VehicleCheck out;
    uintptr_t system = 0, table = 0, begin = 0, end = 0;
    if (!setup || !read(setup + SETUP_ENTRANTS_SYSTEM, system) || !system || !read(system + SYSTEM_VEHICLES, table) || !table ||
        !read(table + TABLE_BEGIN, begin) || !read(table + TABLE_END, end) || !begin || end <= begin ||
        (end - begin) % TABLE_SLOT || (end - begin) / TABLE_SLOT > size_t(UINT16_MAX) + 1)
        return out;
    const size_t slots = (end - begin) / TABLE_SLOT;
    out.known = true;
    for (uint16_t id : database_ids(list, ENTRANT_VEHICLE_ID, read)) {
        ++out.entrants;
        if (ids)
            id = alias_of(ids->vehicles, id);
        uintptr_t row = 0;
        if (id >= slots)
            row = 0;
        else if (!read(begin + id * TABLE_SLOT + TABLE_SLOT_ROW, row))
            return {};
        if (row)
            continue;
        ++out.missing;
        out.ids += (out.ids.empty() ? "" : ",") + std::to_string(id);
    }
    return out;
}

inline std::string missing_text(const VehicleCheck &v)
{
    return "this install has no car for " + std::to_string(v.missing) + " of the " + std::to_string(v.entrants) +
           " entrants of its session (vehicle id " + v.ids + ")";
}

// Why a replay's session must not load, empty when it may. The game goes on without a car it does not find and then
// restores the replay into a session too small for it. Only a room's replay is stopped: one recorded here runs with the
// cars it was recorded with. `mapped`: the ids were the host's, so a session list or a table that is not found leaves
// the game with none of the cars either.
inline std::string cars_stop(const VehicleCheck &v, const ReplaySessions &sessions, bool room, bool mapped)
{
    if (!room)
        return {};
    if (v.stops())
        return missing_text(v);
    const EntrantSpan now = sessions.now();
    if (mapped && entrant_count(now.first, now.second) <= 0)
        return "its session has no entrants to build cars from" + (sessions.why.empty() ? "" : " (" + sessions.why + ")");
    if (mapped && !v.known)
        return "the game's vehicle table does not read, so none of its cars can be found";
    return {};
}

}
