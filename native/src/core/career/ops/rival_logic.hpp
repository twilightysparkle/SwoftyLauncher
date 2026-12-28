#pragma once

#include <cstddef>
#include <cstdint>
#include <functional>
#include <mutex>
#include <set>
#include <string>
#include <utility>
#include <vector>

// Whether a human's teammate rivalry has to be rebuilt. The game starts it from
// the line-up of the time, which for a season career is the game's own until
// the season's line-up is applied, and keeps it until its next refresh.
namespace career::ops::rival {

constexpr uint8_t kTeammate = 0;
constexpr uint32_t kNone = 0x3fff0000u;

struct Entry {
    uintptr_t at = 0;
    uint8_t type = 0;
    bool finished = false;
    uint32_t rival = kNone;
};

// One rivalry manager's list; `owner` is the driver it belongs to.
struct Tracker {
    uint32_t owner = kNone;
    std::vector<Entry> entries;
};

struct Seat {
    uint32_t driver = kNone, team = kNone;
    bool car = false;
};

struct State {
    bool lists_read = false;
    std::vector<Tracker> trackers;
    std::vector<Seat> seats;
    bool in_session = false;
    bool season_read = false;
    uint32_t season = 0, weekend = 0, weekends = 0;
    bool season_extra = false;
    bool component_ready = false;
};

enum class Why { Finished, Himself, Released, OtherTeam };

struct Stale {
    uint32_t owner = kNone, owner_team = kNone, rival = kNone, rival_team = kNone;
    Why why = Why::Finished;
};

// Nothing: no teammate rivalry is out of date, or it can't be told. Wait: one
// is, but the game can't be called now. Report: one is, and the call is left
// out. Refresh: make the call.
enum class Act { Nothing, Wait, Report, Refresh };

// left: rivalries marked over that are not acted on, since a rivalry that ran
// its course can't be told from one a seat move ended.
struct Decision {
    Act act = Act::Nothing;
    std::vector<Stale> stale, left;
    std::string why;
};

// Keys compare by the id in the upper half and the byte in the lowest, as the
// game compares them.
inline bool same_key(uint32_t a, uint32_t b) { return (a & 0xffff00ffu) == (b & 0xffff00ffu); }
inline bool no_key(uint32_t k) { return (k & 0xffff0000u) == kNone; }

inline const Seat *seat_of(const std::vector<Seat> &seats, uint32_t driver)
{
    for (auto &s : seats)
        if (same_key(s.driver, driver))
            return &s;
    return nullptr;
}

inline bool seated(const Seat *s) { return s && s->car && !no_key(s->team); }

// A rivalry marked over counts only when its rival drives for someone else and
// no running teammate rivalry is listed; any other one goes to `left`.
inline std::vector<Stale> stale_teammates(const State &s, std::vector<Stale> *left = nullptr)
{
    std::vector<Stale> out;
    for (auto &t : s.trackers) {
        const Seat *own = seat_of(s.seats, t.owner);
        if (!seated(own))
            continue;
        bool running = false;
        for (auto &e : t.entries)
            running = running || (e.type == kTeammate && !e.finished);
        for (auto &e : t.entries) {
            if (e.type != kTeammate || (e.finished && running))
                continue;
            const Seat *other = seat_of(s.seats, e.rival);
            Stale x{t.owner, own->team, e.rival, other ? other->team : kNone, Why::Finished};
            bool wrong = true;
            if (same_key(e.rival, t.owner))
                x.why = Why::Himself;
            else if (no_key(e.rival) || (other && !seated(other)))
                x.why = Why::Released;
            else if (other && !same_key(other->team, own->team))
                x.why = Why::OtherTeam;
            else
                wrong = false; // the right rival, or one the game keeps because he is no entrant
            if (wrong)
                out.push_back(x);
            else if (e.finished && left) {
                x.why = Why::Finished;
                left->push_back(x);
            }
        }
    }
    return out;
}

inline Decision decide(const State &s, bool enabled, bool proven_build, bool bound)
{
    Decision d;
    if (!s.lists_read) {
        d.why = "the rivalry lists or the line-up can't be read";
        return d;
    }
    d.stale = stale_teammates(s, &d.left);
    if (d.stale.empty())
        return d;
    d.act = Act::Wait;
    bool all_seated = true;
    for (auto &t : s.trackers)
        all_seated = all_seated && seated(seat_of(s.seats, t.owner));
    if (s.in_session)
        d.why = "a session is running";
    else if (!s.season_read)
        d.why = "the championship or its season can't be read";
    else if (!s.weekends || s.weekend >= s.weekends)
        d.why = "the season has no current race weekend";
    else if (!s.season_extra || !s.component_ready)
        d.why = "the career is not fully built";
    else if (!all_seated)
        d.why = "a player has no seat";
    else {
        d.act = Act::Report;
        if (!enabled)
            d.why = "left as it is: the refresh is off";
        else if (!proven_build)
            d.why = "left as it is: not checked on this game build";
        else if (!bound)
            d.why = "left as it is: the game's refresh was not found";
        else
            d.act = Act::Refresh;
    }
    return d;
}

// One call or one report for each career, season and weekend, and each reason
// to wait said once.
class Ledger {
public:
    bool take(const std::string &weekend) { return done_.insert(weekend).second; }
    bool taken(const std::string &weekend) const { return done_.count(weekend) != 0; }
    bool say(const std::string &line) { return said_.insert(line).second; }
    void forget()
    {
        done_.clear();
        said_.clear();
    }

private:
    std::set<std::string> done_, said_;
};

inline std::string weekend_key(const std::string &career, uint32_t season, uint32_t weekend)
{
    return career + "/" + std::to_string(season) + "/" + std::to_string(weekend);
}

// The check is asked for on whatever thread the game is on and runs from the
// next flow tick. A loaded save asks for the ledger to be forgotten: it may be
// an older one of a weekend already dealt with.
class Pending {
public:
    struct Work {
        bool forget = false, run = false;
        std::string moment, career;
    };

    void ask(const std::string &moment, const std::string &career)
    {
        std::lock_guard<std::mutex> g(mu_);
        work_.run = true;
        work_.moment = moment;
        work_.career = career;
    }

    void loaded()
    {
        std::lock_guard<std::mutex> g(mu_);
        work_ = {};
        work_.forget = true;
    }

    Work take(bool on_flow_thread)
    {
        std::lock_guard<std::mutex> g(mu_);
        Work out;
        if (on_flow_thread)
            std::swap(out, work_);
        return out;
    }

private:
    std::mutex mu_;
    Work work_;
};

template <class Career, class Check>
void step(Pending &pending, Ledger &ledger, bool on_flow_thread, Career &&career_now, Check &&check)
{
    Pending::Work w = pending.take(on_flow_thread);
    if (w.forget)
        ledger.forget();
    if (w.run && w.career == career_now())
        check(w.moment);
}

inline std::string place(const std::string &moment, const State &s)
{
    if (!s.season_read)
        return moment + ", season and weekend unread";
    return moment + ", season " + std::to_string(s.season) + " weekend " + std::to_string(s.weekend);
}

// The entries of types other than the teammate one that the call ended: gone,
// or finished since.
inline std::vector<Entry> ended_others(const std::vector<Entry> &before, const std::vector<Entry> &after)
{
    std::vector<Entry> out;
    for (auto &b : before) {
        if (b.type == kTeammate || b.finished)
            continue;
        bool running = false;
        for (auto &a : after)
            running = running || (a.at == b.at && a.type == b.type && !a.finished);
        if (!running)
            out.push_back(b);
    }
    return out;
}

using Label = std::function<std::string(uint32_t stat)>;

inline std::string named(const Label &label, uint32_t key) { return no_key(key) ? std::string("nobody") : label(key >> 16); }

inline std::string listing(const std::string &place, const Stale &x, const Label &driver, const Label &team)
{
    return "teammate rival (" + place + "): " + named(driver, x.owner) + " of " + named(team, x.owner_team) + " has " +
           named(driver, x.rival) + " of " + named(team, x.rival_team) + " listed";
}

inline std::string stale_line(const std::string &place, const Stale &x, const Label &driver, const Label &team,
                              const std::string &outcome)
{
    const char *why = x.why == Why::Finished   ? "that rivalry is over"
                      : x.why == Why::Himself  ? "it is the player"
                      : x.why == Why::Released ? "he has no seat"
                                               : "he drives for another team";
    return listing(place, x, driver, team) + ", and " + why + "; " + outcome;
}

inline std::string left_line(const std::string &place, const Stale &x, const Label &driver, const Label &team)
{
    return listing(place, x, driver, team) +
           ", marked over; a normal end can't be told from a seat move here, so it is left to the game's next weekend start";
}

// The line of a check that found nothing to do, naming what is listed.
inline std::string match_line(const std::string &place, const State &s, const Label &driver, const Label &team)
{
    std::string names;
    for (auto &t : s.trackers)
        for (auto &e : t.entries)
            if (e.type == kTeammate && !e.finished) {
                const Seat *other = seat_of(s.seats, e.rival);
                names += (names.empty() ? ": " : ", ") + named(driver, t.owner) + " has " + named(driver, e.rival) + " of " +
                         named(team, other ? other->team : kNone);
            }
    return "teammate rival (" + place + "): rivals match the line-up" + (names.empty() ? ": none running" : names);
}

} // namespace career::ops::rival
