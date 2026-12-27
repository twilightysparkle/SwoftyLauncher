#pragma once

#include "core/career/standings_read.hpp"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

// A career's standings the game built before the season's points were in, and the one rebuild they get for it, without
// the game: standings_drop.cpp reports each rebuild and asks take() from the flow frame. The game keeps the results and
// not the totals, so a rebuild with the points in is right. One rebuild per loaded career: whatever the game or an add-on
// does in answer to it, it never brings another.

namespace runtime::standings_recount {

// What a rebuild counted with: the career season's rules, none of them, or whatever a session load holds.
enum class Rules { in, out, unchanged };

// The list the game rebuilds (the championship's, at Championship::list_vtable) and whether it was handed points of its
// own, which a second rebuild would lose.
struct List {
    uint64_t at = 0, vtable = 0;
    bool extras = false;
};

constexpr const char *ENV = "SWOFTY_STANDINGS_RECOUNT";

// Whether a rebuild may ever be owed: only when turned on, and then when the build's layout holds.
template <class Layout> bool armed(bool on, Layout &&layout_holds) { return on && layout_holds(); }

constexpr uint64_t SETTLED_MS = 750;
constexpr uint32_t UPDATING = 2;

inline constexpr const char *BUSY[] = {"StateTeamHQTimeAdvance", "StateTeamHQToSession", "StateTeamHQEndOfSeason",
                                       "StateTeamHQSeasonBreak", "StateLoadSession",     "StateSession",
                                       "StateUnloadSession"};

// Whether the rebuild may run now. status(name, age_ms) is the flow state's status, 0 for none. Team HQ takes input as soon
// as it updates and a player can end the season from there, so the rebuild may run from the first frame on. With Team HQ's
// own state not seen updating it waits until the update has settled, and looks only when `due`.
template <class Status> bool team_hq_ready(Status &&status, bool due)
{
    uint64_t age = 0;
    for (const char *name : BUSY)
        if (status(name, age))
            return false;
    if (status("StateTeamHQUpdate", age) != UPDATING)
        return false;
    uint64_t hq = 0;
    return status("StateTeamHQ", hq) == UPDATING || (due && age >= SETTLED_MS);
}

enum class Act { wait, rebuild, extras };

class Recount {
public:
    void rebuilt(const List &list, Rules with)
    {
        if (with == Rules::in)
            owed_ = {};
        else if (with == Rules::out) {
            if (!owed_.at)
                first_update_ = 0;
            owed_ = list;
        }
    }

    bool owed() const { return owed_.at && !done_; }

    // `current` is the loaded career's own list, `points_in` whether its season's points are in the setup mode now.
    Act take(const List &current, bool points_in)
    {
        if (!owed() || !points_in || current.at != owed_.at || current.vtable != owed_.vtable)
            return Act::wait;
        const bool extras = owed_.extras;
        owed_ = {};
        done_ = true;
        return extras ? Act::extras : Act::rebuild;
    }

    // When Team HQ first updated with this rebuild owed.
    uint64_t first_update(uint64_t at)
    {
        if (!first_update_)
            first_update_ = at;
        return first_update_;
    }

    void unload()
    {
        done_ = false;
        first_update_ = 0;
    }

private:
    List owed_;
    bool done_ = false;
    uint64_t first_update_ = 0;
};

// The drivers' points of each session around the rebuild. New points move the totals, never who finished ahead of whom, so
// a change means a result changed or an add-on put points of its own in.
namespace sd = runtime::standings_drop;

inline bool read_scores(uint64_t standings, sd::Read read, void *user, std::vector<sd::PointsRound> &out)
{
    size_t rounds = 0;
    return ::career::standings::rounds_of(standings + sd::POINTS_ROUNDS, read, user, rounds) &&
           sd::read_points(standings, read, user, out) && out.size() == rounds;
}

inline int32_t points_of(const std::vector<sd::Record> &session, uint32_t key)
{
    int32_t sum = 0;
    for (const sd::Record &r : session)
        if (sd::same_key(r.key, key))
            sum += r.points;
    return sum;
}

inline std::vector<sd::Record> session_of(const std::vector<sd::PointsRound> &rounds, size_t round, uint32_t id)
{
    std::vector<sd::Record> out;
    if (round < rounds.size())
        for (const sd::PointsSession &s : rounds[round])
            if (s.id == id)
                out.insert(out.end(), s.records.begin(), s.records.end());
    return out;
}

// The driver ids of one session that score, or go below zero, without having done so before, or are on the other side of a
// driver they were ahead of or behind. Drivers level on points before or after are in no order.
inline std::vector<uint32_t> reordered(const std::vector<sd::Record> &before, const std::vector<sd::Record> &after)
{
    std::vector<uint32_t> keys;
    for (const auto *side : {&before, &after})
        for (const sd::Record &r : *side)
            if (std::none_of(keys.begin(), keys.end(), [&](uint32_t k) { return sd::same_key(k, r.key); }))
                keys.push_back(r.key);
    std::vector<uint32_t> out;
    for (uint32_t a : keys) {
        const int32_t was = points_of(before, a), now = points_of(after, a);
        const bool moved = std::any_of(keys.begin(), keys.end(), [&](uint32_t b) {
            const int32_t b_was = points_of(before, b), b_now = points_of(after, b);
            return (was > b_was && now < b_now) || (was < b_was && now > b_now);
        });
        if (moved || (was <= 0 && now > 0) || (was >= 0 && now < 0))
            out.push_back(a >> 16);
    }
    std::sort(out.begin(), out.end());
    return out;
}

constexpr size_t SESSIONS_NAMED = 4;

// What the log names of the sessions whose order changed, "" when none did.
inline std::string order_changes(const std::vector<sd::PointsRound> &before, const std::vector<sd::PointsRound> &after)
{
    std::string named;
    size_t sessions = 0;
    for (size_t r = 0; r < std::max(before.size(), after.size()); r++) {
        std::vector<uint32_t> ids;
        for (const auto *side : {&before, &after})
            if (r < side->size())
                for (const sd::PointsSession &s : (*side)[r])
                    if (std::find(ids.begin(), ids.end(), s.id) == ids.end())
                        ids.push_back(s.id);
        for (uint32_t id : ids) {
            const std::vector<uint32_t> drivers = reordered(session_of(before, r, id), session_of(after, r, id));
            if (drivers.empty() || ++sessions > SESSIONS_NAMED)
                continue;
            named +=
                (named.empty() ? "" : "; ") + ("round " + std::to_string(r + 1)) + " session " + std::to_string(id) + " drivers";
            for (uint32_t d : drivers)
                named += " " + std::to_string(d);
        }
    }
    return sessions ? std::to_string(sessions) + " session(s): " + named + (sessions > SESSIONS_NAMED ? "; ..." : "") : "";
}

}
