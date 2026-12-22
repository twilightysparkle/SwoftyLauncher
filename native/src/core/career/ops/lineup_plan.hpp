#pragma once
#include <algorithm>
#include <array>
#include <cstdint>
#include <string>
#include <tuple>
#include <vector>

// career::apply_lineup's planner for a career.season record (request form "season"): pure logic over
// an abstract view of the career's entrant rows, so native/test builds it on the host. The executor
// (career_ops.cpp) writes the plan through the game's Driver Career sequence.
//
//   slot N       the data group's slot table (set_slots): slot N races as team stat slot_teams[N-1]
//   seat k       a race seat of that team: the row with a car, the team and team position k
//   target       a seat's driver from the record, resolved to a stat id (-1: not in the drivers table)
//
// Rules, seat by seat in record order: a slot outside the table, a driver not in the drivers table, a
// driver without a single career row, a driver already targeted at an earlier seat, the player's row
// (never moved) and the player's seat (never given away) are refused; a driver already on his seat is
// unchanged; any other driver is moved. A race-seat holder of a seat that got a target, who is not the
// player and is targeted nowhere, is released. Mid-season changes are not planned here.

namespace career::ops::plan {

constexpr int kSeats = 2;

struct Row {
    uint32_t driver = 0;
    int team = -1;
    int position = -1;
    bool car = false;
    bool human = false;
    bool contracted = false;
};

struct Team {
    int slot = 0;
    std::array<std::string, kSeats> refs{};
    std::array<int, kSeats> drivers{-1, -1};
};

struct Input {
    std::string data_group;
    bool have_slots = false;
    std::vector<uint32_t> slot_teams;
    std::vector<Team> teams;
};

struct Move {
    uint32_t driver = 0; // stat id
    int team = -1;
    int seat = 0;
};

struct Plan {
    std::vector<Move> moves;
    std::vector<uint32_t> releases; // stat ids
    size_t unchanged = 0;
    std::vector<std::string> refusals;
    int player_team = -1;
};

inline uint32_t stat_of(uint32_t key) { return key >> 16; }

inline bool driver_key(uint32_t key, int stat)
{
    return stat >= 0 && stat_of(key) == static_cast<uint32_t>(stat) && (key & 0xffu) == 0;
}

inline int single_row(const std::vector<Row> &rows, int stat)
{
    int hit = -1;
    for (size_t i = 0; i < rows.size(); ++i)
        if (driver_key(rows[i].driver, stat)) {
            if (hit >= 0)
                return -2;
            hit = static_cast<int>(i);
        }
    return hit;
}

inline int holder_of(const std::vector<Row> &rows, int team, int seat)
{
    for (size_t i = 0; i < rows.size(); ++i)
        if (rows[i].car && rows[i].team == team && rows[i].position == seat)
            return static_cast<int>(i);
    return -1;
}

// The game's season change can seat a driver on a team with no team position (the replacement for a player who left),
// and a team's two cars can then lack a seat number or share one. A row with a car races for its team whatever its
// position says, so the rules below count cars, not numbers.

inline bool numbered(const Row &r) { return r.position >= 0 && r.position < kSeats; }

// Never released to make room: a player (either one of a Co-op career) and a created driver (domain bits set).
inline bool releasable(const Row &r) { return !r.human && (r.driver & 0xffu) == 0; }

// The seat a racing driver holds: his number, else one his team's numbered drivers leave free, the unnumbered drivers
// taking those in order, the ones under contract first. -1: no car, or two others already hold the seats.
inline int seat_of(const std::vector<Row> &rows, int idx)
{
    const Row &r = rows[static_cast<size_t>(idx)];
    if (!r.car || r.team < 0)
        return -1;
    if (numbered(r))
        return r.position;
    bool taken[kSeats] = {};
    int ahead = 0;
    for (int i = 0; i < static_cast<int>(rows.size()); ++i) {
        const Row &o = rows[static_cast<size_t>(i)];
        if (i == idx || !o.car || o.team != r.team)
            continue;
        if (numbered(o))
            taken[o.position] = true;
        else if (o.contracted != r.contracted ? o.contracted : i < idx)
            ++ahead;
    }
    for (int k = 0; k < kSeats; ++k)
        if (!taken[k] && !ahead--)
            return k;
    return -1;
}

// The row a driver coming to this seat from outside it replaces (-1: the seat is free). Two other cars on one number
// can't be told apart by seat: on the asked seat, or with nobody else on it, the one without a contract goes, else the
// later row. Without a numbered holder on a team
// with two cars, an unnumbered driver with no contract goes before one with a contract.
inline int occupant(const std::vector<Row> &rows, int team, int seat, int incoming)
{
    std::vector<int> others;
    int cars = 0;
    for (int i = 0; i < static_cast<int>(rows.size()); ++i) {
        const Row &r = rows[static_cast<size_t>(i)];
        if (!r.car || r.team != team)
            continue;
        ++cars;
        if (i != incoming)
            others.push_back(i);
    }
    auto goes_first = [&](int i) {
        const Row &r = rows[static_cast<size_t>(i)];
        return std::make_tuple(releasable(r), !r.contracted, i);
    };
    int twin = -1;
    for (int a : others)
        for (int b : others) {
            const Row &x = rows[static_cast<size_t>(a)], &y = rows[static_cast<size_t>(b)];
            if (a != b && numbered(x) && x.position == y.position && (twin < 0 || goes_first(a) > goes_first(twin)))
                twin = a;
        }
    int h = holder_of(rows, team, seat);
    if (twin >= 0 && (h < 0 || rows[static_cast<size_t>(twin)].position == seat))
        return twin;
    if (h >= 0)
        return h;
    int loose = -1, at_seat = -1;
    bool mixed = false;
    for (int i : others) {
        const Row &r = rows[static_cast<size_t>(i)];
        if (numbered(r))
            continue;
        if (loose >= 0 && rows[static_cast<size_t>(loose)].contracted != r.contracted)
            mixed = true;
        if (loose < 0 || (rows[static_cast<size_t>(loose)].contracted && !r.contracted))
            loose = i;
        if (seat_of(rows, i) == seat)
            at_seat = i;
    }
    if (cars < kSeats)
        return -1;
    return mixed || at_seat < 0 ? loose : at_seat;
}

struct Placed {
    int row = -1;
    int team = -1;
    int seat = 0;
};

// The row of a player or created driver whose seat `mover` would take (-1: none). He can't be released to make room,
// so only a batch that seats him elsewhere may take the seat. With no number he holds no seat against a driver already
// on his team.
inline int blocked(const std::vector<Row> &rows, int mover, int team, int seat, const std::vector<Placed> &moving)
{
    int h = occupant(rows, team, seat, mover);
    if (h < 0 || h == mover || releasable(rows[static_cast<size_t>(h)]))
        return -1;
    const Row &m = rows[static_cast<size_t>(mover)];
    if (m.car && m.team == team && !numbered(rows[static_cast<size_t>(h)]))
        return -1;
    bool leaves = std::any_of(moving.begin(), moving.end(),
                              [&](const Placed &p) { return p.row == h && (p.team != team || p.seat != seat); });
    return leaves ? -1 : h;
}

struct Reposition {
    int row = -1;
    int seat = 0;
};

// Which of a batch's moves a protected row stops. `held` has that row for each wanted move (-1: none), `moving` the
// moves left to write. A `whole` batch (a seat change or swap) is refused when any of its moves is stopped.
struct Screen {
    std::vector<int> held;
    std::vector<Placed> moving;
    bool refused = false;
};

inline Screen screen(const std::vector<Row> &rows, const std::vector<Placed> &wanted, bool whole)
{
    Screen s;
    s.held.assign(wanted.size(), -1);
    std::vector<Placed> live = wanted;
    for (size_t i = 0; i < wanted.size(); ++i) {
        const Placed &w = wanted[i];
        if (w.row < 0)
            continue;
        int h = blocked(rows, w.row, w.team, w.seat, live);
        if (h >= 0) {
            s.held[i] = h;
            s.refused = whole;
            std::erase_if(live, [&](const Placed &p) { return p.row == w.row; });
        }
    }
    if (s.refused)
        return s;
    for (auto &p : live)
        if (p.row >= 0)
            s.moving.push_back(p);
    return s;
}

// The rows a batch puts or leaves on a seat, one entry per row: a repositioned mover ends on the reposition's seat.
inline std::vector<Placed> kept_rows(const std::vector<Row> &rows, const std::vector<Placed> &moving,
                                     const std::vector<Reposition> &repositions)
{
    std::vector<Placed> kept = moving;
    for (auto &m : repositions) {
        auto it = std::find_if(kept.begin(), kept.end(), [&](const Placed &p) { return p.row == m.row; });
        if (it != kept.end())
            it->seat = m.seat;
        else if (rows[static_cast<size_t>(m.row)].car)
            kept.push_back({m.row, rows[static_cast<size_t>(m.row)].team, m.seat});
    }
    return kept;
}

struct Trim {
    std::vector<int> releases; // row indices
    std::vector<Placed> renumber;
};

// What a batch must also write so that no team it seats drivers on ends with more than two cars or with two cars on
// one number. `kept` are the rows the batch puts or leaves on a seat, `leaving` the rows it releases. A team over two
// releases, in order: a car without a contract before one with; among equals a car on a number the batch gives away,
// then a car with no number, then any other, then the later row. A car that stays without a number, or on a kept driver's, takes the free one.
inline Trim trim(const std::vector<Row> &rows, const std::vector<Placed> &kept, const std::vector<int> &leaving)
{
    Trim t;
    std::vector<int> teams;
    for (auto &k : kept)
        if (std::find(teams.begin(), teams.end(), k.team) == teams.end())
            teams.push_back(k.team);
    auto placed = [&](int i) { return std::any_of(kept.begin(), kept.end(), [&](const Placed &p) { return p.row == i; }); };
    for (int team : teams) {
        bool taken[kSeats] = {};
        int cars = 0;
        for (auto &k : kept)
            if (k.team == team) {
                taken[k.seat] = true;
                ++cars;
            }
        std::vector<int> others;
        for (int i = 0; i < static_cast<int>(rows.size()); ++i) {
            const Row &r = rows[static_cast<size_t>(i)];
            if (!r.car || r.team != team || placed(i) || std::find(leaving.begin(), leaving.end(), i) != leaving.end())
                continue;
            others.push_back(i);
            ++cars;
        }
        auto keep_rank = [&](int i) {
            const Row &r = rows[static_cast<size_t>(i)];
            int number = !numbered(r) ? 1 : taken[r.position] ? 0 : 2;
            return std::make_tuple(!releasable(r), r.contracted, number, -i);
        };
        std::sort(others.begin(), others.end(), [&](int a, int b) { return keep_rank(a) < keep_rank(b); });
        size_t gone = 0;
        while (cars > kSeats && gone < others.size() && releasable(rows[static_cast<size_t>(others[gone])])) {
            t.releases.push_back(others[gone++]);
            --cars;
        }
        for (size_t i = others.size(); i-- > gone;) {
            const Row &r = rows[static_cast<size_t>(others[i])];
            if (numbered(r) && !taken[r.position]) {
                taken[r.position] = true;
                continue;
            }
            if (r.human)
                continue;
            for (int k = 0; k < kSeats; ++k)
                if (!taken[k]) {
                    taken[k] = true;
                    t.renumber.push_back({others[i], team, k});
                    break;
                }
        }
    }
    return t;
}

// Whose car and seat data a driver moving onto `team` takes (row index, -1: the named or numbered holder, else his
// teammate, as before). `moving` and `leaving` are the batch's rows, `used` the sources earlier moves took. A driver
// coming from outside takes the data of a car that goes: the holder's if he goes, else another's.
inline int seat_source(const std::vector<Row> &rows, int mover, int team, int seat, int holder, const std::vector<Placed> &moving,
                       const std::vector<int> &leaving, const std::vector<int> &used)
{
    auto has = [](const std::vector<int> &v, int i) { return std::find(v.begin(), v.end(), i) != v.end(); };
    auto to_other_team = [&](int i) {
        return std::any_of(moving.begin(), moving.end(), [&](const Placed &p) { return p.row == i && p.team != team; });
    };
    auto goes = [&](int i) {
        const Row &r = rows[static_cast<size_t>(i)];
        return i >= 0 && r.car && r.team == team && !has(used, i) && (has(leaving, i) || to_other_team(i));
    };
    if (holder < 0)
        holder = holder_of(rows, team, seat);
    const Row &m = rows[static_cast<size_t>(mover)];
    if (m.car && m.team == team) {
        bool swap = holder >= 0 && holder != mover &&
                    std::any_of(moving.begin(), moving.end(), [&](const Placed &p) { return p.row == holder && p.team == team; });
        return swap ? holder : mover;
    }
    if (holder >= 0 && goes(holder))
        return holder;
    for (int i = 0; i < static_cast<int>(rows.size()); ++i)
        if (goes(i))
            return i;
    return -1;
}

inline std::string seat_name(int slot, int seat) { return "slot " + std::to_string(slot) + " seat " + std::to_string(seat + 1); }

inline Plan plan(const Input &in, const std::vector<Row> &rows)
{
    Plan p;
    for (auto &r : rows)
        if (r.human && r.team >= 0)
            p.player_team = r.team;
    struct Taken {
        uint32_t stat;
        int slot, seat;
    };
    std::vector<Taken> taken;
    struct Seat {
        int team, seat, row;
    };
    std::vector<Seat> targeted;
    std::vector<Placed> placed;
    for (auto &t : in.teams)
        for (int k = 0; k < kSeats; ++k) {
            if (t.refs[k].empty())
                continue;
            std::string where = seat_name(t.slot, k);
            if (!in.have_slots) {
                p.refusals.push_back(where + ": " + t.refs[k] + ": no slot table for data group " +
                                     (in.data_group.empty() ? "(none)" : in.data_group));
                continue;
            }
            if (t.slot < 1 || static_cast<size_t>(t.slot) > in.slot_teams.size()) {
                p.refusals.push_back(where + ": " + t.refs[k] + ": the slot table of " + in.data_group + " has " +
                                     std::to_string(in.slot_teams.size()) + " slot(s)");
                continue;
            }
            int team = static_cast<int>(in.slot_teams[static_cast<size_t>(t.slot - 1)]);
            int stat = t.drivers[k];
            if (stat < 0) {
                p.refusals.push_back(where + ": " + t.refs[k] + " is not in the drivers table");
                continue;
            }
            int idx = single_row(rows, stat);
            if (idx < 0) {
                p.refusals.push_back(where + ": " + t.refs[k] +
                                     (idx == -2 ? " has more than one career row" : " has no career row"));
                continue;
            }
            auto dup =
                std::find_if(taken.begin(), taken.end(), [&](const Taken &x) { return x.stat == static_cast<uint32_t>(stat); });
            if (dup != taken.end()) {
                p.refusals.push_back(where + ": " + t.refs[k] + " is already seated at " + seat_name(dup->slot, dup->seat));
                continue;
            }
            int h = occupant(rows, team, k, idx);
            if (h >= 0 && rows[h].human && h != idx) {
                p.refusals.push_back(where + ": " + t.refs[k] + ": the player's seat");
                continue;
            }
            const Row &r = rows[static_cast<size_t>(idx)];
            bool there = r.car && r.team == team && r.position == k;
            if (h >= 0 && h != idx && !there && !releasable(rows[h])) {
                p.refusals.push_back(where + ": " + t.refs[k] + ": a created driver's seat, who is never released");
                continue;
            }
            if (r.human && !there) {
                p.refusals.push_back(where + ": " + t.refs[k] + " is the player, who is never moved");
                continue;
            }
            taken.push_back({static_cast<uint32_t>(stat), t.slot, k});
            targeted.push_back({team, k, idx});
            placed.push_back({idx, team, k});
            if (there)
                ++p.unchanged;
            else
                p.moves.push_back({stat_of(r.driver), team, k});
        }
    for (auto &s : targeted) {
        if (holder_of(rows, s.team, s.seat) < 0)
            continue;
        int h = occupant(rows, s.team, s.seat, s.row);
        if (!releasable(rows[h]))
            continue;
        uint32_t stat = stat_of(rows[h].driver);
        bool kept = std::any_of(taken.begin(), taken.end(), [&](const Taken &x) { return x.stat == stat; });
        bool listed = std::find(p.releases.begin(), p.releases.end(), stat) != p.releases.end();
        if (!kept && !listed)
            p.releases.push_back(stat);
    }
    std::vector<int> leaving;
    for (uint32_t stat : p.releases)
        if (int i = single_row(rows, static_cast<int>(stat)); i >= 0)
            leaving.push_back(i);
    for (int i : trim(rows, placed, leaving).releases)
        p.releases.push_back(stat_of(rows[static_cast<size_t>(i)].driver));
    return p;
}

struct Given {
    uint32_t driver = 0; // stat id
    int team = -1;
    int seat = 0;
};

// apply_teams with a line-up in the request: the line-up's seats stand and the record's seats join them. A record
// move the line-up makes too is left to it; a record move whose driver the line-up seats elsewhere, or into a seat
// the line-up gives another driver, is refused; a release of a driver the line-up seats is dropped.
inline void defer_to(Plan &p, const std::vector<Given> &lineup)
{
    auto seat_text = [](int team, int seat) { return "team " + std::to_string(team) + " seat " + std::to_string(seat + 1); };
    std::vector<Move> kept;
    for (auto &m : p.moves) {
        auto same = std::find_if(lineup.begin(), lineup.end(), [&](const Given &g) { return g.driver == m.driver; });
        if (same != lineup.end()) {
            if (same->team != m.team || same->seat != m.seat)
                p.refusals.push_back("driver " + std::to_string(m.driver) + ": the request's line-up seats him at " +
                                     seat_text(same->team, same->seat) + ", not the season record's " +
                                     seat_text(m.team, m.seat));
            continue;
        }
        auto other =
            std::find_if(lineup.begin(), lineup.end(), [&](const Given &g) { return g.team == m.team && g.seat == m.seat; });
        if (other != lineup.end()) {
            p.refusals.push_back(seat_text(m.team, m.seat) + ": the request's line-up gives it to driver " +
                                 std::to_string(other->driver) + ", not the season record's driver " + std::to_string(m.driver));
            continue;
        }
        kept.push_back(m);
    }
    p.moves = std::move(kept);
    p.releases.erase(std::remove_if(p.releases.begin(), p.releases.end(),
                                    [&](uint32_t d) {
                                        return std::any_of(lineup.begin(), lineup.end(),
                                                           [&](const Given &g) { return g.driver == d; });
                                    }),
                     p.releases.end());
}

} // namespace career::ops::plan
