#pragma once

#include <cstddef>
#include <cstdint>
#include <set>
#include <string>
#include <string_view>
#include <vector>

// Pure logic of team.vehicle_override (vehicle_override.cpp), which the host test covers
// (native/test/vehicle_override_test.cpp).
//
// A session's own copy of the entrant records (Session +0x20..+0x28, 0x88 each; re/research/session_vehicle_swap.md)
// carries each entrant's vehicle ref at +0x5c ((stat id << 16) | kind 0) and its vehicle customisation (livery preset)
// key at +0x64 (high word 0x3fff: none, the vehicle's own livery). Game_ChampionshipGameMode_BuildSessionSettings
// resolves the car of every entrant from that copy at each session load. An override changes the seats of one package
// team: an entrant is the team's when its vehicle ref names the team's own car, and a seat is its team position
// (+0x80), which the core writes as the seat's index in the package team's drivers list. The record later in load
// order wins a seat two overrides name, and the plan says so. A write keeps what it found, the session it was made in
// and the entrant's driver, team and seat. Putting it back, or writing it again, first finds that entrant in that
// session's list, and writes only while the record holds what is expected: both values, or neither.

namespace swofty_core::apply::content::vehicle_override {

inline constexpr uint32_t NO_KEY = 0x3fff0000u;
inline constexpr int64_t STAT_MAX = 16382; // vehicle ids live in 14 bits where the game packs one (lower.hpp)
inline constexpr std::size_t RECORD_SIZE = 0x88, MAX_ENTRANTS = 64;
inline constexpr std::size_t VEHICLE_REF = 0x5c, CUSTOMISATION = 0x64, TEAM_POSITION = 0x80, DRIVER = 0x52, TEAM = 0x5a;
inline constexpr std::size_t SESSION_ID = 0x8, SESSION_BEGIN = 0x20, SESSION_END = 0x28;

inline constexpr uint32_t ref_of(int64_t stat) { return uint32_t(stat & 0xffff) << 16; }
inline constexpr int64_t stat_of_ref(uint32_t ref) { return int64_t(ref >> 16); }
inline constexpr bool valid_stat(int64_t stat) { return stat >= 0 && stat <= STAT_MAX; }

// SWOFTY_VEHICLE_OVERRIDE: on for "1", "on" and "true"; anything else, or no variable, leaves the feature off.
inline bool enabled(std::string_view v) { return v == "1" || v == "on" || v == "true"; }

// The session an override is checked against: the apply context at the session load.
struct Session {
    std::string mode, type, track;
    int year = 0;
    bool has_year = false;
};

struct When {
    std::string track;
    int year = 0;
    std::vector<std::string> session_types;
};

inline bool when_matches(const When &w, const Session &s)
{
    if (!w.track.empty() && w.track != s.track)
        return false;
    if (w.year != 0 && (!s.has_year || s.year != w.year))
        return false;
    if (w.session_types.empty())
        return true;
    for (const std::string &t : w.session_types)
        if (t == s.type)
            return true;
    return false;
}

// Why the overrides do not run in this game mode, or empty when they do: Grand Prix, and the careers while the save
// splice fires career.saving (so a save never stores an override). Time Trial fills its cars elsewhere; online modes
// (online_career, and "unknown" for every other *_online label) and a shared session would desync the other players'
// copies, but for a room whose addon set is known (room_set): there the room's online career is a career, and each
// record is checked against the set (room_refusal). The other modes are not checked.
inline std::string mode_refusal(const std::string &mode, bool room, bool room_set, const std::string &save_blocked)
{
    if (room && !room_set)
        return "this is a shared session (room): a car only this game swaps would differ from the other players' cars";
    if (mode == "online_career" && !room)
        return "an online career: a car only this game swaps would differ from the other players' copies";
    if (mode == "time_trial")
        return "Time Trial fills its cars from whole lists of its own (Sess_TimeTrialMode_FillDescriptor)";
    if (mode == "grand_prix")
        return {};
    if (mode == "my_team" || mode == "driver_career" || mode == "online_career") {
        if (!save_blocked.empty())
            return "a career needs the save splice's career.saving to put the team's car back before each save (" + save_blocked +
                   ")";
        return {};
    }
    return "game mode " + (mode.empty() ? std::string("unknown") : mode) +
           " is not Grand Prix or a career (online modes are refused)";
}

// In a room with a known addon set, why one override record does not run, or empty when it does: its owner and every
// addon that edits it are in the set, which both games run (the core and the standard library always are).
inline std::string room_refusal(const std::string &owner, const std::vector<std::string> &editors,
                                const std::set<std::string> &set)
{
    auto in = [&](const std::string &a) {
        return a.empty() || a == "game" || a == "swofty.core" || a == "swofty.std" || set.count(a);
    };
    if (!in(owner))
        return owner + " is not one of the room career's addons, so the other game may not have this override";
    for (const std::string &a : editors)
        if (!in(a))
            return a + " edits it and is not one of the room career's addons";
    return {};
}

// The seats (team positions) of a package team that the override's drivers name: each driver's index in the team's
// drivers list. No drivers: every seat (an empty list). A driver the team does not name is an error in `why`.
inline bool seats_of(const std::vector<std::string> &team_drivers, const std::vector<std::string> &wanted,
                     std::vector<int> &seats, std::string &why)
{
    seats.clear();
    for (const std::string &d : wanted) {
        int at = -1;
        for (std::size_t i = 0; i < team_drivers.size(); i++)
            if (team_drivers[i] == d) {
                at = int(i);
                break;
            }
        if (at < 0) {
            why = "the team names no seat for driver " + d;
            return false;
        }
        bool have = false;
        for (int s : seats)
            have = have || s == at;
        if (!have)
            seats.push_back(at);
    }
    return true;
}

// One override resolved against the store, armed for the session.
struct Target {
    std::string id;
    std::size_t order = 0;     // load order: a higher one wins a seat
    int64_t team_vehicle = -1; // the stat id of the package team's own car
    std::vector<int> seats;    // empty: every seat
    uint32_t vehicle_ref = 0;  // ref_of(the override vehicle's stat id)
    uint32_t livery_key = NO_KEY;
};

// One record of the session's entrant copy, as read.
struct Entrant {
    uintptr_t at = 0;
    uint32_t vehicle_ref = 0, customisation = 0;
    uint16_t team_position = 0, driver = 0, team = 0;
};

// Who a record is: it has no vtable or id of its own.
struct Identity {
    uint16_t driver = 0, team = 0, seat = 0;
    bool operator==(const Identity &) const = default;
};

struct Write {
    uintptr_t at = 0;
    uint32_t vehicle_before = 0, vehicle_after = 0, livery_before = 0, livery_after = 0;
    std::string id;
    Identity who{};
    uintptr_t session = 0;
    uint32_t session_id = 0;
    bool torn = false; // one of the two values is written and the other is not, by a write of the core's that failed
};

struct Plan {
    std::vector<Write> writes; // the new writes; a record already holding a kept write is left as it is
    std::size_t kept = 0;      // records that still hold a write made at an earlier fill of this session
    std::vector<std::string> lines;
};

inline bool seat_matches(const Target &t, uint16_t position)
{
    if (t.seats.empty())
        return true;
    for (int s : t.seats)
        if (s == int(position))
            return true;
    return false;
}

inline std::string hex32(uint32_t v)
{
    static const char digits[] = "0123456789abcdef";
    std::string s = "0x";
    for (int i = 7; i >= 0; i--)
        s += digits[(v >> (i * 4)) & 0xf];
    return s;
}

// What one fill writes. A record that holds a kept write (same address, still the written values) is counted as kept,
// so every fill of a session gives the same answer and the loader's keep checks see the same cars.
inline Plan plan(const std::vector<Target> &targets, const std::vector<Entrant> &entrants, const std::vector<Write> &kept)
{
    Plan p;
    for (const Entrant &e : entrants) {
        bool held = false;
        for (const Write &w : kept)
            if (w.at == e.at && ((w.vehicle_after == e.vehicle_ref && w.livery_after == e.customisation) ||
                                 (w.torn && (w.vehicle_after == e.vehicle_ref || w.livery_after == e.customisation)))) {
                held = true;
                break;
            }
        if (held) {
            p.kept++;
            continue;
        }
        const Target *win = nullptr;
        std::vector<const Target *> all;
        for (const Target &t : targets)
            if (stat_of_ref(e.vehicle_ref) == t.team_vehicle && seat_matches(t, e.team_position)) {
                all.push_back(&t);
                if (!win || t.order >= win->order)
                    win = &t;
            }
        if (!win)
            continue;
        if (all.size() > 1) {
            std::string names;
            for (const Target *t : all)
                if (t != win)
                    names += (names.empty() ? "" : ", ") + t->id;
            p.lines.push_back("seat " + std::to_string(e.team_position) + " of the car with stat id " +
                              std::to_string(stat_of_ref(e.vehicle_ref)) + ": " + win->id + " wins (later in load order) over " +
                              names);
        }
        if (win->vehicle_ref == e.vehicle_ref && win->livery_key == e.customisation)
            continue;
        p.writes.push_back({e.at,
                            e.vehicle_ref,
                            win->vehicle_ref,
                            e.customisation,
                            win->livery_key,
                            win->id,
                            {e.driver, e.team, e.team_position}});
    }
    return p;
}

// Where the remembered entrant's record is now, or 0: the session is still the one the write was made in, and its list
// holds an entrant with the same driver, team and seat. The list may have moved since.
template <class Read> uintptr_t find_record(const Write &w, Read &&read)
{
    uint32_t id = 0;
    uint64_t begin = 0, end = 0;
    if (!read(w.session + SESSION_ID, id) || id != w.session_id || !read(w.session + SESSION_BEGIN, begin) ||
        !read(w.session + SESSION_END, end) || end < begin || (end - begin) % RECORD_SIZE ||
        (end - begin) / RECORD_SIZE > MAX_ENTRANTS)
        return 0;
    auto same = [&](uintptr_t at) {
        Identity who;
        return read(at + DRIVER, who.driver) && read(at + TEAM, who.team) && read(at + TEAM_POSITION, who.seat) && who == w.who;
    };
    if (w.at >= begin && w.at < end && !((w.at - begin) % RECORD_SIZE) && same(w.at))
        return w.at;
    for (uintptr_t at = uintptr_t(begin); at < end; at += RECORD_SIZE)
        if (same(at))
            return at;
    return 0;
}

enum class Move {
    done,    // both values written
    there,   // the record already holds them
    gone,    // the entrant is not there any more
    changed, // the record holds something else
    refused, // a write failed and the record is as it was
    torn,    // a write failed, and so did taking the first one back
};

// Writes one record's override (back false) or puts the team's car back (back true).
template <class Read, class Store> Move move_write(Write &w, bool back, Read &&read, Store &&store)
{
    uintptr_t at = find_record(w, read);
    uint32_t vehicle = 0, livery = 0;
    if (!at || !read(at + VEHICLE_REF, vehicle) || !read(at + CUSTOMISATION, livery))
        return Move::gone;
    w.at = at;
    uint32_t from_vehicle = back ? w.vehicle_after : w.vehicle_before, to_vehicle = back ? w.vehicle_before : w.vehicle_after;
    uint32_t from_livery = back ? w.livery_after : w.livery_before, to_livery = back ? w.livery_before : w.livery_after;
    if (vehicle == to_vehicle && livery == to_livery) {
        w.torn = false;
        return Move::there;
    }
    bool ours = w.torn ? (vehicle == from_vehicle || vehicle == to_vehicle) && (livery == from_livery || livery == to_livery)
                       : vehicle == from_vehicle && livery == from_livery;
    if (!ours)
        return Move::changed;
    Move failed = w.torn ? Move::torn : Move::refused;
    if (!store(at + VEHICLE_REF, to_vehicle))
        return failed;
    if (store(at + CUSTOMISATION, to_livery)) {
        w.torn = false;
        return Move::done;
    }
    if (store(at + VEHICLE_REF, vehicle))
        return failed;
    w.torn = true;
    return Move::torn;
}

// The writes in the game's memory now, and those put back for a save that are written again after it.
struct Writes {
    std::vector<Write> kept, taken;
};

struct Moved {
    int done = 0;
    std::vector<std::string> skipped;
};

inline std::string skip_line(const Write &w, Move move, bool back)
{
    std::string who = w.id + ": entrant (driver " + std::to_string(w.who.driver) + ", team " + std::to_string(w.who.team) +
                      ", seat " + std::to_string(w.who.seat) + ") ";
    if (move == Move::gone)
        return who + "is not in that session's list any more; nothing written";
    if (move == Move::changed)
        return who + "holds something else since; left as it is";
    if (move == Move::torn)
        return who + "was left with one of its two values written; the next put back tries both again";
    return who + (back ? "could not be written; it keeps the override's car, in a save too"
                       : "could not be written; it keeps the team's car");
}

// Puts every kept write back. One that cannot be written stays kept, so the next put back tries it again.
template <class Read, class Store> Moved take_back(Writes &s, Read &&read, Store &&store)
{
    Moved out;
    std::vector<Write> stuck;
    for (auto it = s.kept.rbegin(); it != s.kept.rend(); ++it) {
        Write w = *it;
        Move m = move_write(w, true, read, store);
        if (m == Move::done || m == Move::there) {
            out.done += m == Move::done;
            s.taken.push_back(w);
            continue;
        }
        out.skipped.push_back(skip_line(w, m, true));
        if (m == Move::refused || m == Move::torn)
            stuck.push_back(w);
    }
    s.kept = std::move(stuck);
    return out;
}

// Writes what take_back put back once more, into the same entrants.
template <class Read, class Store> Moved write_again(Writes &s, Read &&read, Store &&store)
{
    Moved out;
    for (Write w : s.taken) {
        bool have = false;
        for (const Write &k : s.kept)
            have = have || (k.session == w.session && k.session_id == w.session_id && k.who == w.who);
        if (have)
            continue;
        Move m = move_write(w, false, read, store);
        if (m == Move::done || m == Move::there) {
            out.done += m == Move::done;
            s.kept.push_back(w);
            continue;
        }
        out.skipped.push_back(skip_line(w, m, false));
        if (m == Move::torn)
            s.kept.push_back(w);
    }
    s.taken.clear();
    return out;
}

}
