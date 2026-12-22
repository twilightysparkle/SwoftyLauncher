#pragma once

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <string>
#include <tuple>
#include <vector>

#include "core/boxes/era/box.hpp"
#include "core/boxes/era/continue_pick.hpp"

namespace runtime::era {

// Replay load. A replay saved on a box's session names swofty_f1, which holds one entrant list per box, and the game
// sets the entrants manager's list (+0xe18) only when a setup mode offers exactly one. The game's Theatre load restores
// the replay's session entrants, and the core picks the list that holds every one of their teams: the most of their
// vehicles, then drivers, then a race list over a Time Trial list, then setup order. A list already set (left from an
// earlier session) is replaced only by one that fits the replay better.
//
// With no such list the load goes on, except when it is certain to crash: Sess_Loader's entrant step switches on the
// game setup mode's byte +0xf9, and its cases 0 and 3 read the list without a check. Then the load is stopped like a
// Continue's.
constexpr size_t SETUP_MODE_LIST_KIND = 0xf9;
// A replay's session load follows its read within seconds; a read older than this belongs to a session that never came.
constexpr int64_t REPLAY_LOAD_WINDOW_MS = 60000;

struct ReplayIds {
    std::vector<uint16_t> teams, vehicles, drivers;

    bool operator==(const ReplayIds &) const = default;
};

struct ReplayList {
    std::string name;
    ReplayIds ids;
    bool time_trial = false;
};

struct ReplayPick {
    int64_t index = -1;
    std::string line;
};

inline size_t shared_ids(const std::vector<uint16_t> &want, const std::vector<uint16_t> &have)
{
    std::vector<uint16_t> h = distinct_teams(have);
    size_t n = 0;
    for (uint16_t id : distinct_teams(want))
        n += std::binary_search(h.begin(), h.end(), id) ? 1 : 0;
    return n;
}

// Holds every team, then how many vehicles, then how many drivers.
inline std::tuple<bool, size_t, size_t> replay_fit(const ReplayIds &replay, const ReplayIds &list)
{
    const size_t want = distinct_teams(replay.teams).size();
    return {want && shared_ids(replay.teams, list.teams) == want, shared_ids(replay.vehicles, list.vehicles),
            shared_ids(replay.drivers, list.drivers)};
}

// index -1: no list to set. With `selected` (the list the game has already), that is also when nothing fits better.
inline ReplayPick replay_list(const std::vector<ReplayList> &lists, const ReplayIds &replay, const std::string &setup_mode,
                              const ReplayIds *selected = nullptr)
{
    ReplayPick p;
    const std::string mode = setup_mode.empty() ? std::string("?") : setup_mode;
    std::tuple<bool, size_t, size_t, bool> best{};
    std::vector<size_t> ties;
    for (size_t i = 0; i < lists.size(); ++i) {
        auto [holds, vehicles, drivers] = replay_fit(replay, lists[i].ids);
        if (!holds)
            continue;
        std::tuple<bool, size_t, size_t, bool> fit{holds, vehicles, drivers, !lists[i].time_trial};
        if (ties.empty() || fit > best) {
            best = fit;
            ties.assign(1, i);
        } else if (fit == best) {
            ties.push_back(i);
        }
    }
    const std::string teams = team_text(distinct_teams(replay.teams));
    if (ties.empty()) {
        p.line = "no entrant list of setup mode " + mode + " (" + std::to_string(lists.size()) +
                 " offered) holds the replay's teams (" + teams + ")";
        return p;
    }
    const ReplayList &l = lists[ties[0]];
    if (selected && replay_fit(replay, l.ids) <= replay_fit(replay, *selected))
        return p;
    p.index = int64_t(ties[0]);
    p.line = "setup mode " + mode +
             (selected ? " had a list that fits the replay less; loading " : " left the list empty; loading ") + l.name +
             ", which holds all " + std::to_string(distinct_teams(replay.teams).size()) + " teams, " +
             std::to_string(std::get<1>(best)) + " of " + std::to_string(distinct_teams(replay.vehicles).size()) +
             " vehicles and " + std::to_string(std::get<2>(best)) + " of " +
             std::to_string(distinct_teams(replay.drivers).size()) + " drivers of the replay";
    for (size_t i = 1; i < ties.size(); ++i)
        p.line += (i == 1 ? "; matching as well: " : ", ") + lists[ties[i]].name;
    return p;
}

// Reads the replay against the lists of its setup mode. With some left out (a box press leaves one), the one that is
// left can hold the replay's teams and still be another season's, so the lists left out are compared too: read(load,
// true) puts them behind the others, where a list is picked only when it fits better than all of those. Then restore()
// puts them back and the replay is read again. False when it can't be read.
template <class Load, class Read, class Restore> bool read_replay_whole(Load &r, bool narrowed, Read read, Restore restore)
{
    if (!read(r, false))
        return false;
    Load whole;
    if (!narrowed || !read(whole, true) || whole.pick.index < int64_t(r.ptrs.size()))
        return true;
    restore();
    r = {};
    return read(r, false);
}

inline bool replay_crashes_without_list(uint8_t list_kind) { return list_kind == 0 || list_kind == 3; }

inline std::string replay_cause()
{
    return ". A season add-on the replay was recorded with being off does this, and so can a replay recorded in another "
           "player's room or on another PC, whose team ids differ, or a custom or unknown team in it. ";
}

inline std::string replay_stop(const std::string &why)
{
    return "Replay load stopped: " + why + replay_cause() + "F1 25 closes now instead of crashing on it";
}

inline std::string replay_refusal(const std::string &why)
{
    return "Replay load refused: " + why + replay_cause() + "The game shows its load failed message and stays in the menu";
}

// Slot of the load's progress object that reports its end: (progress, read). The game calls it after the replay's
// modules are restored and before Game_Replay_LoadFullReplay returns; with read 0 it shows its load failed message.
constexpr size_t PROGRESS_FINISHED = 5;
constexpr size_t PROGRESS_SLOTS = 16;
// What Game_Replay_LoadFullReplay returns for a cancelled load. Its job then puts the modules back as they were before
// the load, and does not mark the replay as broken, as it does for 1.
constexpr uint64_t REPLAY_LOAD_CANCELLED = 4;

struct ReplayRestored {
    // The session entrants are not the ones from before the read, so they are the replay's.
    bool entrants_changed = false;
    bool has_list = false, list_found = false;
    uint8_t list_kind = 0xff;
    std::string setup_mode;
    // It was recorded in someone else's room and no list here holds its teams (replay_rooms.hpp).
    bool room = false;
};

// Whether the session entrants after a read are the replay's. The game puts the ones from before back when a load is
// refused; should it not, the same replay opened again finds its own entrants there, so those count as the replay's too.
inline bool replay_entrants(const ReplayIds &now, const ReplayIds &before, const ReplayIds &refused)
{
    return now != before || (!now.teams.empty() && now == refused);
}

// Only a load that is certain to crash, or to put another season's cars in a room's replay, is refused. Anything unsure
// goes on to the check at StateLoadSession.
inline bool replay_refused(const ReplayRestored &r)
{
    if (!r.entrants_changed || r.list_found || r.setup_mode != HOST)
        return false;
    return r.room || (!r.has_list && replay_crashes_without_list(r.list_kind));
}

// read_at is set by the game's full replay load (a job thread) and consumed by the next StateLoadSession; the player
// choosing anything on the home screen first, or the load never coming, drops it.
struct ReplayHold {
    std::atomic<int64_t> read_at{0};
    uintptr_t setup = 0, list = 0, was = 0;

    // A call that only reads the header says nothing about a load.
    void game_loaded(bool full, int result, int64_t now)
    {
        if (full)
            read_at = result ? 0 : now;
    }

    void left() { read_at = 0; }

    bool take(int64_t now)
    {
        const int64_t at = read_at.exchange(0);
        return at && now - at <= REPLAY_LOAD_WINDOW_MS;
    }

    void filled(uintptr_t at, uintptr_t with, uintptr_t before) { setup = at, list = with, was = before; }

    void forget() { setup = list = was = 0; }

    // True when the list set for the replay is still selected: `before` is what to put back.
    bool release(uintptr_t setup_now, uintptr_t selected_now, uintptr_t &before)
    {
        const bool ours = list && setup == setup_now && list == selected_now;
        before = was;
        forget();
        return ours;
    }
};

}
