#pragma once

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

#include "core/career/walk.hpp"
#include "core/runtime/json.hpp"

// R&D as the game holds it, for every team in both career modes, read through a read callback so the walks run on
// fake memory in the host test (native/test/career_rnd_test.cpp). rnd.cpp checks every offset here against the KB
// structs (swofty::game) and makes the game calls. Ported from the Career Mode Editor's rnd.cpp (0.4.11).
//
// UpgradesComponent: per-team Upgrades models +0x298..+0x2a0 (pointers), CareerTimeComponent +0x2c0 whose
// current_minutes +0x2b0 / 1440 is the game's day. Upgrades (0x1b10): mode +0x8 (0 Driver Career, 1/2 My Team), team
// key +0xc, trees +0xe0 (two UpgradeTree of 0xc40), tree count +0x1960, owner cache +0x1aa8. UpgradeTree: instances
// +0x10..+0x18 of 0xe0. UpgradeInstance: name +0x10, node hash +0x58, cost +0x5c, cost to develop +0x60, research days
// +0x68, develop days +0x6c, department +0x72, facility level to unlock +0x74, row flag +0x7c (0xff a team row),
// research start/end day +0x7e/+0x80, develop start/end +0x98/+0x9a, state history +0xc0..+0xc8. UpgradeStateEntry
// (0x10): owner +0, day +4, state +8, adaptation +9, enabled +0xc, facility locked +0xd; the last entry is the current
// state.
namespace career::rnd {

using walk::array;
using walk::c_string;
using walk::Json;
using walk::Mem;

constexpr size_t COMP_UPGRADES = 0x298, COMP_TIME = 0x2c0, TIME_MINUTES = 0x2b0;
constexpr size_t UP_SIZE = 0x1b10, UP_MODE = 0x8, UP_KEY = 0xc, UP_TREES = 0xe0, UP_TREE_COUNT = 0x1960, UP_OWNER_CACHE = 0x1aa8;
constexpr size_t TREE_SIZE = 0xc40, TREE_INSTANCES = 0x10;
constexpr size_t INST_SIZE = 0xe0, INST_NAME = 0x10, INST_HASH = 0x58, INST_COST = 0x5c, INST_COST_DEV = 0x60, INST_DAYS = 0x68,
                 INST_DAYS_DEV = 0x6c, INST_DEPT = 0x72, INST_UNLOCK = 0x74, INST_ROW = 0x7c, INST_RES_START = 0x7e,
                 INST_RES_END = 0x80, INST_DEV_START = 0x98, INST_DEV_END = 0x9a, INST_STATES = 0xc0;
constexpr size_t STATE_SIZE = 0x10, STATE_OWNER = 0x0, STATE_DAY = 0x4, STATE_STATE = 0x8, STATE_ADAPT = 0x9, STATE_ENABLED = 0xc,
                 STATE_LOCKED = 0xd;

constexpr uint32_t MINUTES_PER_DAY = 1440;
constexpr size_t MAX_TEAMS = 64, MAX_INSTANCES = 0x180, MAX_STATES = 0x1000;
constexpr uint32_t OWNER_NONE = 0x3fff0000u;
constexpr uint8_t TEAM_ROW = 0xff, DEPT_TYRES = 4, ADAPT_NEEDED = 1, ADAPTING = 3;
constexpr uint16_t NO_DAY = 0xffff;
constexpr int MAX_DAYS = 365;

enum State : uint8_t {
    Unavailable = 0,
    Available = 1,
    InProgress = 2,
    Completed = 3,
    Failed = 4,
    Invalid = 5,
    PendingDevelopment = 6,
    InDevelopment = 7,
    PendingFitting = 8,
};

inline const char *state_name(unsigned s)
{
    static const char *const k[] = {"unavailable", "available",           "in_progress",    "completed",      "failed",
                                    "invalid",     "pending_development", "in_development", "pending_fitting"};
    return s < 9 ? k[s] : "unknown";
}

inline const char *const DEPT_NAMES[] = {"aerodynamics", "chassis", "durability", "powertrain", "tyres"};

inline const char *dept_name(unsigned d) { return d < 5 ? DEPT_NAMES[d] : "other"; }

inline bool owner_valid(uint32_t o) { return (o & 0xffff0000u) != OWNER_NONE; }

inline bool same_key(uint32_t a, uint32_t b) { return ((a ^ b) & 0xffff00ffu) == 0; }

struct Last {
    bool ok = false;
    size_t count = 0;
    uint32_t owner = OWNER_NONE;
    uint16_t day = NO_DAY;
    uint8_t state = Invalid, adaptation = 0;
    bool enabled = false, locked = false, dev_history = false;
};

inline Last last_of(const Mem &m, uint64_t inst)
{
    Last l;
    uint64_t b = 0;
    size_t n = 0;
    if (!array(m, inst + INST_STATES, STATE_SIZE, MAX_STATES, b, n))
        return l;
    l.ok = true;
    l.count = n;
    for (size_t i = 0; i < n; ++i) {
        uint8_t s = 0;
        if (!m.get(b + i * STATE_SIZE + STATE_STATE, s)) {
            l.ok = false;
            return l;
        }
        if (s == PendingDevelopment || s == InDevelopment || s == PendingFitting)
            l.dev_history = true;
    }
    if (!n)
        return l;
    uint64_t e = b + (n - 1) * STATE_SIZE;
    uint8_t enabled = 0, locked = 0;
    if (!m.get(e + STATE_OWNER, l.owner) || !m.get(e + STATE_DAY, l.day) || !m.get(e + STATE_STATE, l.state) ||
        !m.get(e + STATE_ADAPT, l.adaptation) || !m.get(e + STATE_ENABLED, enabled) || !m.get(e + STATE_LOCKED, locked)) {
        l.ok = false;
        return l;
    }
    l.enabled = enabled != 0;
    l.locked = locked != 0;
    return l;
}

struct Inst {
    uint64_t at = 0;
    uint32_t hash = 0;
    uint8_t dept = 0, tree = 0, row = TEAM_ROW;
    int32_t cost = 0, cost_dev = 0, days = 0, days_dev = 0, unlock = 0;
    uint16_t res_start = NO_DAY, res_end = NO_DAY, dev_start = NO_DAY, dev_end = NO_DAY;
    std::string name;
};

inline bool read_inst(const Mem &m, uint64_t at, uint8_t tree, Inst &i)
{
    i.at = at;
    i.tree = tree;
    uint64_t name = 0;
    if (!m.get(at + INST_HASH, i.hash) || !m.get(at + INST_DEPT, i.dept) || !m.get(at + INST_COST, i.cost) ||
        !m.get(at + INST_COST_DEV, i.cost_dev) || !m.get(at + INST_DAYS, i.days) || !m.get(at + INST_DAYS_DEV, i.days_dev) ||
        !m.get(at + INST_UNLOCK, i.unlock) || !m.get(at + INST_ROW, i.row) || !m.get(at + INST_RES_START, i.res_start) ||
        !m.get(at + INST_RES_END, i.res_end) || !m.get(at + INST_DEV_START, i.dev_start) || !m.get(at + INST_DEV_END, i.dev_end))
        return false;
    if (m.get(at + INST_NAME, name))
        i.name = c_string(m, name);
    return true;
}

// The upgrades the game lists: every department but Tyres, and a Tyres upgrade only once swofty.rnd-tyres-thermal
// (or anything else in the mutators' department gates) has enabled it with a real state.
inline bool listed(const Inst &i, const Last &l)
{
    if (i.dept < DEPT_TYRES)
        return true;
    return i.dept == DEPT_TYRES && l.ok && l.count && l.enabled && l.state != Invalid;
}

struct Team {
    uint64_t up = 0;
    uint32_t key = 0, owner = OWNER_NONE;
    uint8_t mode = 0;
    uint64_t trees = 0;
    bool player = false;
};

struct Entrant {
    uint32_t team = 0, driver = 0;
    bool human = false;
};

struct Ctx {
    uint64_t comp = 0;
    uint16_t day = 0;
    int humans = 0;
    std::vector<Team> teams;
    uint32_t player_team = OWNER_NONE;
    bool have_player = false;
};

// Every team's Upgrades model with its owner: the player's driver for the player's team, else the team's first
// entrant. Teams with no tree (or more than two) are left out, as the game's own walks do.
inline bool load(const Mem &m, uint64_t comp, const std::vector<Entrant> &es, Ctx &c, std::string &why)
{
    c = Ctx{};
    c.comp = comp;
    uint64_t time = 0;
    uint32_t minutes = 0;
    if (!comp || !m.get(comp + COMP_TIME, time) || !time || !m.get(time + TIME_MINUTES, minutes)) {
        why = "the career clock does not read";
        return false;
    }
    c.day = uint16_t(minutes / MINUTES_PER_DAY);
    uint64_t b = 0;
    size_t n = 0;
    if (!array(m, comp + COMP_UPGRADES, 8, MAX_TEAMS, b, n)) {
        why = "the per-team upgrade models are not laid out as expected";
        return false;
    }
    const Entrant *me = nullptr;
    int humans = 0;
    for (auto &e : es)
        if (e.human) {
            me = &e;
            ++humans;
        }
    c.humans = humans;
    if (humans != 1)
        me = nullptr;
    bool found = false;
    for (size_t k = 0; k < n; ++k) {
        Team t;
        if (!m.get(b + k * 8, t.up) || !t.up || !m.get(t.up + UP_KEY, t.key) || !m.get(t.up + UP_MODE, t.mode) ||
            !m.get(t.up + UP_TREE_COUNT, t.trees) || t.trees == 0 || t.trees > 2)
            continue;
        t.player = me && same_key(t.key, me->team);
        if (t.player) {
            t.owner = me->driver;
            c.player_team = t.key;
            found = true;
        } else {
            for (auto &e : es)
                if (same_key(e.team, t.key)) {
                    t.owner = e.driver;
                    break;
                }
        }
        c.teams.push_back(t);
    }
    c.have_player = found;
    return true;
}

template <class F> void each_inst(const Mem &m, const Team &t, F &&f)
{
    for (uint64_t k = 0; k < t.trees; ++k) {
        uint64_t b = 0;
        size_t n = 0;
        if (!array(m, t.up + UP_TREES + k * TREE_SIZE + TREE_INSTANCES, INST_SIZE, MAX_INSTANCES, b, n))
            continue;
        for (size_t i = 0; i < n; ++i) {
            Inst x;
            if (!read_inst(m, b + i * INST_SIZE, uint8_t(k), x))
                continue;
            Last l = last_of(m, x.at);
            if (listed(x, l))
                f(x, l);
        }
    }
}

inline const Team *find_team(const Ctx &c, int64_t team)
{
    if (team < 0) {
        for (auto &t : c.teams)
            if (t.player)
                return &t;
        return nullptr;
    }
    for (auto &t : c.teams)
        if (t.key == uint32_t(team))
            return &t;
    return nullptr;
}

// The owner a transition is made for: the upgrade's last state owner, else the team's.
inline uint32_t owner_for(const Team &t, const Last &l) { return l.count && owner_valid(l.owner) ? l.owner : t.owner; }

// A request: {"team": "player" | team key, "upgrade": node hash | "name": upgrade name | "department": name or 0..4
// with "all": true, "car": 0 | 1 (one of the team's two cars; both when missing), "days": 0..365 (research and develop;
// 0 or none is instant)}. Each car has its own tree: tree k is the team's car k.
struct Request {
    int64_t team = -1;
    int64_t upgrade = -1;
    std::string name;
    int dept = -1;
    bool all = false;
    int days = 0;
    int car = -1;
};

inline int dept_of(const json::Value &v)
{
    if (v.type == json::Value::Num)
        return v.n == double(int(v.n)) && v.n >= 0 && v.n <= DEPT_TYRES ? int(v.n) : -2;
    if (v.type == json::Value::Str) {
        for (int d = 0; d <= DEPT_TYRES; ++d)
            if (v.s == DEPT_NAMES[d])
                return d;
        return -2;
    }
    return v.type == json::Value::Null ? -1 : -2;
}

inline bool parse_request(const std::string &text, Request &r, std::string &why)
{
    json::Value j;
    r = Request{};
    if (!json::parse(text, j) || j.type != json::Value::Obj) {
        why = "the request is not a JSON object";
        return false;
    }
    const json::Value &team = j["team"], &up = j["upgrade"], &name = j["name"], &all = j["all"], &days = j["days"],
                      &car = j["car"];
    if (team.type == json::Value::Num) {
        if (team.n != double(int64_t(team.n)) || team.n < 0 || team.n > 4294967295.0) {
            why = "team is \"player\" or a team key";
            return false;
        }
        r.team = int64_t(team.n);
    } else if (!(team.type == json::Value::Null || (team.type == json::Value::Str && team.s == "player"))) {
        why = "team is \"player\" or a team key";
        return false;
    }
    if (up.type != json::Value::Null) {
        if (up.type != json::Value::Num || up.n != double(int64_t(up.n)) || up.n < 0 || up.n > 4294967295.0) {
            why = "upgrade is an upgrade's node hash";
            return false;
        }
        r.upgrade = int64_t(up.n);
    }
    if (name.type != json::Value::Null) {
        if (name.type != json::Value::Str || name.s.empty()) {
            why = "name is an upgrade name";
            return false;
        }
        r.name = name.s;
    }
    r.dept = dept_of(j["department"]);
    if (r.dept == -2) {
        why = "department is aerodynamics, chassis, durability, powertrain, tyres or 0..4";
        return false;
    }
    if (all.type != json::Value::Null && all.type != json::Value::Bool) {
        why = "all is true or false";
        return false;
    }
    r.all = all.type == json::Value::Bool && all.b;
    if (days.type != json::Value::Null) {
        if (days.type != json::Value::Num || days.n != double(int(days.n)) || days.n < 0 || days.n > MAX_DAYS) {
            why = "days is 0.." + std::to_string(MAX_DAYS);
            return false;
        }
        r.days = int(days.n);
    }
    if (car.type != json::Value::Null) {
        if (car.type != json::Value::Num || (car.n != 0 && car.n != 1)) {
            why = "car is 0 or 1";
            return false;
        }
        r.car = int(car.n);
    }
    int picks = (r.upgrade >= 0) + !r.name.empty() + r.all;
    if (picks != 1) {
        why = "name one upgrade (upgrade or name), or all with an optional department";
        return false;
    }
    if (!r.all && r.dept >= 0) {
        why = "department goes with all";
        return false;
    }
    return true;
}

inline std::vector<Inst> pick(const Mem &m, const Team &t, const Request &r)
{
    std::vector<Inst> out;
    each_inst(m, t, [&](const Inst &i, const Last &) {
        if (r.upgrade >= 0 && i.hash != uint32_t(r.upgrade))
            return;
        if (!r.name.empty() && i.name != r.name)
            return;
        if (r.all && r.dept >= 0 && i.dept != r.dept)
            return;
        if (r.car >= 0 && i.tree != r.car)
            return;
        out.push_back(i);
    });
    return out;
}

enum class Stage { Research, Develop };

// The lifecycle is the game's g_Career_UpgradeLifecycle: 2 is research -> develop -> fit (My Team), anything else
// research only, where Completed means researched and fitted.
inline bool done_for(uint8_t s, Stage st, bool develop_lifecycle)
{
    if (!develop_lifecycle)
        return s == Completed;
    if (st == Stage::Research)
        return s == Completed || s == PendingDevelopment || s == InDevelopment || s == PendingFitting;
    return s == Completed || s == PendingFitting;
}

enum class Act { Done, Stop, StartResearch, RestartResearch, StartDevelop, RestartDevelop };

struct Step {
    Act act = Act::Done;
    const char *why = nullptr;
};

// One of the game's own transitions toward the stage, from the upgrade's current state; Stop carries the reason.
inline Step plan(const Last &l, Stage st, bool develop_lifecycle)
{
    if (!l.ok || !l.count)
        return {Act::Stop, "no_state"};
    if (done_for(l.state, st, develop_lifecycle))
        return {};
    switch (l.state) {
    case Unavailable:
        return {Act::Stop, l.locked ? "facility_locked" : "prerequisites"};
    case Invalid:
        return {Act::Stop, "invalid"};
    case Available:
        return {Act::StartResearch, nullptr};
    case InProgress:
        return {Act::RestartResearch, nullptr};
    case Failed:
        if (develop_lifecycle && l.dev_history)
            return {Act::StartDevelop, nullptr};
        return {Act::StartResearch, nullptr};
    case PendingDevelopment:
        return develop_lifecycle ? Step{Act::StartDevelop, nullptr} : Step{Act::Stop, "lifecycle"};
    case InDevelopment:
        return develop_lifecycle ? Step{Act::RestartDevelop, nullptr} : Step{Act::Stop, "lifecycle"};
    case PendingFitting:
        return {Act::Stop, "needs_fitting"};
    default:
        return {Act::Stop, "unknown_state"};
    }
}

inline const char *blocked_reason(const Last &l)
{
    if (l.adaptation == ADAPT_NEEDED || l.adaptation == ADAPTING)
        return "adaptation_pending";
    if (l.state == Unavailable)
        return l.locked ? "facility_locked" : "prerequisites";
    return nullptr;
}

inline void upgrade_json(Json &w, const Inst &i, const Last &l, uint16_t day, const std::string &why)
{
    uint8_t s = l.count ? l.state : uint8_t(Invalid);
    w.begin_object();
    w.key("upgrade").integer(i.hash);
    w.key("car").integer(i.tree);
    w.key("name").str(i.name);
    w.key("department").str(dept_name(i.dept));
    w.key("department_id").integer(i.dept);
    w.key("state").str(state_name(s));
    w.key("state_id").integer(s);
    w.key("fitted").boolean(s == Completed);
    uint16_t b = NO_DAY, e = NO_DAY;
    if (s == InProgress)
        b = i.res_start, e = i.res_end;
    else if (s == InDevelopment)
        b = i.dev_start, e = i.dev_end;
    if (b != NO_DAY && e != NO_DAY) {
        w.key("start_day").integer(b);
        w.key("end_day").integer(e);
        double p = e > b ? double(std::clamp<int>(day - b, 0, e - b)) / double(e - b) : 1.0;
        w.key("progress").num(p);
    }
    w.key("cost").integer(i.cost);
    w.key("days").integer(i.days);
    if (i.cost_dev)
        w.key("develop_cost").integer(i.cost_dev);
    if (i.days_dev)
        w.key("develop_days").integer(i.days_dev);
    if (l.adaptation)
        w.key("adaptation").integer(l.adaptation);
    w.key("facility_locked").boolean(l.locked);
    if (i.unlock)
        w.key("facility_level").integer(i.unlock);
    if (i.row != TEAM_ROW)
        w.key("shared").boolean(true);
    if (!why.empty())
        w.key("reason").str(why);
    else if (const char *r = blocked_reason(l))
        w.key("reason").str(r);
    w.end_object();
}

inline void team_head(Json &w, const Ctx &c, const Team &t)
{
    w.key("team").integer(t.key);
    w.key("team_stat").integer(t.key >> 16);
    w.key("player").boolean(t.player);
    w.key("mode").integer(t.mode);
    w.key("owner").integer(t.owner);
    w.key("day").integer(c.day);
}

inline std::string upgrades_json(const Mem &m, const Ctx &c, const Team &t, bool develop_lifecycle)
{
    Json w;
    w.begin_object();
    team_head(w, c, t);
    w.key("lifecycle").str(develop_lifecycle ? "research_develop_fit" : "research_only");
    w.key("upgrades").begin_array();
    each_inst(m, t, [&](const Inst &i, const Last &l) {
        if (l.count)
            upgrade_json(w, i, l, c.day, {});
    });
    w.end_array();
    w.end_object();
    return w.text();
}

// The upgrades an op touched, after it ran, with the reason each one stopped.
inline std::string result_json(const Mem &m, const Ctx &c, const Team &t, const std::vector<Inst> &is,
                               const std::vector<std::string> &why)
{
    Json w;
    w.begin_object();
    team_head(w, c, t);
    w.key("upgrades").begin_array();
    for (size_t n = 0; n < is.size(); ++n)
        upgrade_json(w, is[n], last_of(m, is[n].at), c.day, n < why.size() ? why[n] : std::string());
    w.end_array();
    w.end_object();
    return w.text();
}

struct Counts {
    unsigned total = 0, unavailable = 0, available = 0, researching = 0, researched = 0, developing = 0, pending_fitting = 0,
             fitted = 0, failed = 0, locked = 0;
    void add(const Last &l)
    {
        ++total;
        locked += l.locked;
        switch (l.state) {
        case Unavailable:
            ++unavailable;
            break;
        case Available:
            ++available;
            break;
        case InProgress:
            ++researching;
            break;
        case PendingDevelopment:
            ++researched;
            break;
        case InDevelopment:
            ++developing;
            break;
        case PendingFitting:
            ++pending_fitting;
            break;
        case Completed:
            ++fitted;
            break;
        case Failed:
            ++failed;
            break;
        default:
            break;
        }
    }
};

inline std::string teams_json(const Mem &m, const Ctx &c, bool develop_lifecycle)
{
    Json w;
    w.begin_object();
    w.key("day").integer(c.day);
    w.key("lifecycle").str(develop_lifecycle ? "research_develop_fit" : "research_only");
    w.key("player_team");
    if (c.have_player)
        w.integer(c.player_team);
    else
        w.null();
    w.key("teams").begin_array();
    for (auto &t : c.teams) {
        Counts n;
        each_inst(m, t, [&](const Inst &, const Last &l) {
            if (l.count)
                n.add(l);
        });
        w.begin_object();
        w.key("team").integer(t.key);
        w.key("team_stat").integer(t.key >> 16);
        w.key("player").boolean(t.player);
        w.key("mode").integer(t.mode);
        w.key("owner").integer(t.owner);
        w.key("counts").begin_object();
        w.key("total").integer(n.total);
        w.key("unavailable").integer(n.unavailable);
        w.key("available").integer(n.available);
        w.key("in_progress").integer(n.researching);
        w.key("pending_development").integer(n.researched);
        w.key("in_development").integer(n.developing);
        w.key("pending_fitting").integer(n.pending_fitting);
        w.key("completed").integer(n.fitted);
        w.key("failed").integer(n.failed);
        w.key("facility_locked").integer(n.locked);
        w.end_object();
        w.end_object();
    }
    w.end_array();
    w.end_object();
    return w.text();
}

// The most common reason no upgrade moved, as "<code>: <count> upgrade(s)".
inline std::string nothing_moved(const std::vector<std::string> &why)
{
    std::vector<std::pair<std::string, size_t>> n;
    for (const std::string &w : why) {
        if (w.empty())
            continue;
        auto it = std::find_if(n.begin(), n.end(), [&](const auto &p) { return p.first == w; });
        if (it == n.end())
            n.emplace_back(w, 1);
        else
            ++it->second;
    }
    if (n.empty())
        return "every upgrade is already there";
    std::stable_sort(n.begin(), n.end(), [](const auto &a, const auto &b) { return a.second > b.second; });
    std::string out;
    for (size_t i = 0; i < n.size(); ++i)
        out += (i ? "; " : "") + n[i].first + ": " + std::to_string(n[i].second) + (n[i].second == 1 ? " upgrade" : " upgrades");
    return out;
}

}
