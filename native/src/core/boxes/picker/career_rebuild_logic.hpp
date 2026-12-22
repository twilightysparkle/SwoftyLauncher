#pragma once

#include <cstdint>
#include <string>
#include <utility>

namespace era_picker::career_rebuild {

enum class Step { apply, keep, not_career, off, unknown_season, busy };

struct Facts {
    bool career = false, off = false, season_known = false, applied = false, lock_free = true;
};

inline Step step(const Facts &f)
{
    if (!f.career)
        return Step::not_career;
    if (f.off)
        return Step::off;
    if (!f.lock_free)
        return Step::busy;
    if (!f.season_known)
        return Step::unknown_season;
    return f.applied ? Step::keep : Step::apply;
}

inline bool runs(Step s) { return s == Step::apply; }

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
    case Step::unknown_season:
        return what + ": the career's season is not known yet; the standings build under the game's own rules";
    case Step::busy:
        return what + ": a session load holds the rules; the standings build with what it put in";
    case Step::off:
    case Step::not_career:
        break;
    }
    return std::string();
}

// The career season's rules of one game. Plan has `bool career` and `std::string key` (empty: nothing to put in). Host:
// gate(), season() (cheap), look_up() (the plan, expensive), write(plan), nothing(plan) and say(line).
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
            return pending_.key;
        };
        if (f.career && !f.off && lock_free) {
            const std::string &key = lookups_.key(host.season(), look_up);
            f.season_known = !key.empty();
            f.applied = f.season_known && key == applied_;
        }
        const Step s = step(f);
        if (runs(s) && !looked_up)
            look_up();
        if (std::string said = line(s, what); !said.empty())
            host.say(said);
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
        return !applied_.empty();
    }

    void dropped() { applied_.clear(); }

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
    std::string applied_;
    Lookups lookups_;
};

}
