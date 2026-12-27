#pragma once

#include "core/guards/career/standings_recount_logic.hpp"

#include <cstdint>
#include <string>
#include <utility>

namespace era_picker::career_rebuild {

enum class Step { apply, keep, not_career, off, nothing, busy };

struct Facts {
    bool career = false, off = false, has_rules = false, applied = false, lock_free = true;
};

inline Step step(const Facts &f)
{
    if (!f.career)
        return Step::not_career;
    if (f.off)
        return Step::off;
    if (!f.lock_free)
        return Step::busy;
    if (!f.has_rules)
        return Step::nothing;
    return f.applied ? Step::keep : Step::apply;
}

inline bool runs(Step s) { return s == Step::apply; }

// What the standings the game builds after the step count with.
inline runtime::standings_recount::Rules counted(Step s)
{
    using runtime::standings_recount::Rules;
    switch (s) {
    case Step::apply:
    case Step::keep:
        return Rules::in;
    case Step::nothing:
    case Step::not_career:
        return Rules::out;
    case Step::off:
    case Step::busy:
        break;
    }
    return Rules::unchanged;
}

struct Season {
    std::string career, data_group;
    int year = 0;
    uintptr_t mode = 0;
    bool safety_car = false;
    uint64_t records = 0;
    bool operator==(const Season &) const = default;
};

class Lookups {
public:
    template <class Find> const std::string &key(const Season &s, Find &&find)
    {
        if (!held_ || !(season_ == s))
            keep(s, find());
        return key_;
    }

    void keep(const Season &s, std::string key)
    {
        season_ = s;
        key_ = std::move(key);
        held_ = true;
    }

    void forget() { held_ = false; }

private:
    Season season_;
    std::string key_;
    bool held_ = false;
};

struct Gate {
    bool career = false, off = false;
};

inline std::string line(Step s, const std::string &what)
{
    switch (s) {
    case Step::apply:
        return what + ": the career season's rules go in before the game builds the standings";
    case Step::keep:
        return what + ": the career season's rules are already in";
    case Step::nothing:
        return what + ": the career season puts no rule in";
    case Step::busy:
        return what + ": a session load holds the rules; the standings build with what it put in";
    case Step::off:
    case Step::not_career:
        break;
    }
    return std::string();
}

// The career season's rules of one game. Plan has `bool career`, `std::string key` (empty: nothing to put in) and
// `std::string why` (what the season comes to), `bool game_rules` (the season is known and has nothing to put in, so
// the career races under the game's rules). Host: gate(), season() (cheap), look_up() (the plan, expensive),
// write(plan), nothing(plan), put_back() and say(line).
template <class Plan> class Rules {
public:
    bool hold(Plan plan)
    {
        pending_ = std::move(plan);
        return pending_.career && !pending_.key.empty() && pending_.key == applied_;
    }

    template <class Host> void session_load(Host &host)
    {
        lookups_.forget();
        put_in(host);
    }

    template <class Host> Step rebuild(Host &host, bool lock_free, bool season_changed, const std::string &what)
    {
        Facts f;
        f.lock_free = lock_free;
        if (lock_free && season_changed)
            lookups_.forget();
        const Gate gate = host.gate();
        f.career = gate.career;
        f.off = gate.off;
        bool looked_up = false;
        auto look_up = [&] {
            pending_ = host.look_up();
            looked_up = true;
            why_ = pending_.why;
            game_rules_ = pending_.game_rules;
            return pending_.key;
        };
        if (f.career && !f.off && lock_free) {
            const std::string &key = lookups_.key(host.season(), look_up);
            f.has_rules = !key.empty();
            f.applied = f.has_rules && key == applied_;
        }
        const Step s = step(f);
        if (runs(s) && !looked_up)
            look_up();
        std::string said = line(s, what);
        if (s == Step::nothing) {
            if (why_ == said_why_)
                said.clear();
            else
                said += " (" + why_ + ")";
            said_why_ = why_;
        } else if (s == Step::apply || s == Step::keep) {
            said_why_.clear();
        }
        if (!said.empty())
            host.say(said);
        if (s == Step::nothing && game_rules_ && !applied_.empty()) {
            host.put_back();
            applied_.clear();
        }
        if (runs(s)) {
            put_in(host);
            lookups_.keep(host.season(), applied_);
        } else if (lock_free) {
            pending_ = {};
        }
        return s;
    }

    bool unload()
    {
        pending_ = {};
        lookups_.forget();
        said_why_.clear();
        return !applied_.empty();
    }

    void dropped() { applied_.clear(); }

    bool in() const { return !applied_.empty(); }

private:
    template <class Host> void put_in(Host &host)
    {
        Plan plan = std::move(pending_);
        pending_ = {};
        if (!plan.career || (!plan.key.empty() && plan.key == applied_))
            return;
        applied_.clear();
        if (plan.key.empty()) {
            host.nothing(plan);
            return;
        }
        host.write(plan);
        applied_ = plan.key;
    }

    Plan pending_;
    std::string applied_, why_, said_why_;
    Lookups lookups_;
    bool game_rules_ = false;
};

}
