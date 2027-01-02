#include "capabilities.hpp"

#include <algorithm>

#include <swofty/json.hpp>

#include "sites.h"

namespace f1m {

namespace {

std::vector<std::string> split(std::string_view s)
{
    std::vector<std::string> out;
    while (!s.empty()) {
        auto comma = s.find(',');
        auto part = s.substr(0, comma);
        if (!part.empty())
            out.emplace_back(part);
        if (comma == std::string_view::npos)
            break;
        s.remove_prefix(comma + 1);
    }
    return out;
}

constexpr const char *NOT_ARMED = "not armed (no addon on asks for it)";

} // namespace

bool CapabilityDef::needs_grant(std::string_view method) const
{
    if (session == "*")
        return true;
    for (const auto &m : split(session))
        if (m == method)
            return true;
    return false;
}

const std::vector<std::string> *CapabilityDef::method_rows(std::string_view method) const
{
    for (const auto &[m, rows] : methods)
        if (m == method)
            return &rows;
    return nullptr;
}

const std::vector<CapabilityDef> &capability_defs()
{
    static const std::vector<CapabilityDef> defs = [] {
        std::vector<CapabilityDef> d;
        for (const auto &c : SWOFTY_F1M_CAP_ROWS)
            d.push_back({c.name, c.session, split(c.rows), {}});
        for (const auto &m : SWOFTY_F1M_METHOD_ROWS) {
            if (!m.capability)
                continue;
            for (auto &c : d)
                if (c.name == m.capability)
                    c.methods.emplace_back(m.method, split(m.rows));
        }
        return d;
    }();
    return defs;
}

bool loader_applied(std::string_view capability) { return capability == "track.slots"; }

bool standalone(std::string_view capability)
{
    return loader_applied(capability) || capability == "track.guard" || capability == "heap.guard" || capability == "sql.guard" ||
           capability == "track.entry" || capability == "track.fallback" || capability == "career.advance_lock" ||
           capability == "string.guard" || capability == "career.season_rollover" || capability == "career.board_objectives";
}

bool file_guard(std::string_view capability)
{
    return capability == "track.guard" || capability == "heap.guard" || capability == "sql.guard";
}

std::string_view armed_with(std::string_view capability)
{
    if (capability == "race.puppet.writes" || capability == "race.puppet.knowledge" || capability == "race.puppet.feedback" ||
        capability == "race.puppet.events" || capability == "race.puppet.replays" || capability == "race.puppet.laps" ||
        capability == "race.puppet.start" || capability == "race.puppet.weather" || capability == "race.puppet.tyres" ||
        capability == "race.puppet.stints" || capability == "race.puppet.restart_camera")
        return "race.puppet";
    if (capability == "race.control.no_pause" || capability == "race.control.practice_drivers" ||
        capability == "race.control.line_up" || capability == "race.control.session_setup" ||
        capability == "race.control.start_tyres" || capability == "race.control.practice_setups" ||
        capability == "race.control.release_cards")
        return "race.control";
    if (capability == "race.rules.ers_limit")
        return SWOFTY_F1M_CAP_RACE_RULES;
    if (capability == SWOFTY_F1M_CAP_CAREER_FLOW_AFTER_SAVE)
        return SWOFTY_F1M_CAP_CAREER_FLOW;
    return capability;
}

std::string_view held_with(std::string_view capability)
{
    if (capability == SWOFTY_F1M_CAP_CAREER_IMPORT_FILE || capability == SWOFTY_F1M_CAP_CAREER_IMPORT_IN_PLACE)
        return SWOFTY_F1M_CAP_CAREER_LIVE;
    return capability;
}

RoomCall room_call(std::string_view capability, std::string_view method)
{
    static constexpr struct {
        std::string_view capability, method;
        RoomCall who;
    } CALLS[] = {
        {"", "hello", RoomCall::open},
        {"", "capabilities", RoomCall::open},
        {"", "listen", RoomCall::open},
        {"", "release", RoomCall::open},
        // These two ask for the session's nonce or a name served with it.
        {"", "serve", RoomCall::open},
        {"", "emit", RoomCall::open},
        // Goes on to race.control's.
        {"", "local_command", RoomCall::open},
        {"", "screen", RoomCall::page},
        {"", "log", RoomCall::page},
        {"", "page_free", RoomCall::page},
        {SWOFTY_F1M_CAP_GAME, "state", RoomCall::open},
        {SWOFTY_F1M_CAP_GAME, "subscribe", RoomCall::open},
        {SWOFTY_F1M_CAP_TRACK_SLOTS, "list", RoomCall::open},
        {SWOFTY_F1M_CAP_RACE_READ, "frame", RoomCall::open},
        {SWOFTY_F1M_CAP_RACE_READ, "session_start", RoomCall::open},
        {SWOFTY_F1M_CAP_CAREER_FLOW, "views", RoomCall::open},
        {SWOFTY_F1M_CAP_RACE_CONTROL, "local_command", RoomCall::listed},
        {SWOFTY_F1M_CAP_CAREER_LOOKS, "set", RoomCall::listed},
        {SWOFTY_F1M_CAP_CAREER_LOOKS, "restore", RoomCall::listed},
        {SWOFTY_F1M_CAP_CAREER_LOOKS, "status", RoomCall::listed},
        {SWOFTY_F1M_CAP_CAREER_LOOKS, "probe", RoomCall::listed},
        {SWOFTY_F1M_CAP_RACE_RULES, "set", RoomCall::listed},
        {SWOFTY_F1M_CAP_RACE_RULES, "restore", RoomCall::listed},
        {SWOFTY_F1M_CAP_RACE_RULES, "status", RoomCall::listed},
        {SWOFTY_F1M_CAP_RACE_RULES, "probe", RoomCall::listed},
    };
    for (const auto &c : CALLS)
        if (c.capability == capability && c.method == method)
            return c.who;
    return RoomCall::refused;
}

bool claims(std::string_view capability, std::string_view method)
{
    return capability == SWOFTY_F1M_CAP_CAREER_FLOW && (method == "hold" || method == "advance" || method == "advance_to");
}

bool needs_game(const Arm &arm)
{
    for (const auto &c : arm.capabilities)
        if (!standalone(c) && c != ON_DEMAND)
            return true;
    return false;
}

bool demandable(std::string_view capability)
{
    const std::string_view with = armed_with(capability);
    return !standalone(capability) && with != "track.ai_base" && with != "career.guard" && with != SWOFTY_F1M_CAP_CAREER_LOOKS &&
           with != SWOFTY_F1M_CAP_RACE_RULES;
}

bool shared_method(std::string_view method)
{
    return method.starts_with("gate_") || method == "frame_limit" || method == "local_command";
}

std::string_view capability_of_event(std::string_view event)
{
    if (event == SWOFTY_F1M_EVENT_RACE_TICK || event == SWOFTY_F1M_EVENT_RACE_POSE)
        return SWOFTY_F1M_CAP_RACE_READ;
    if (event == SWOFTY_F1M_EVENT_CONTINUE_PRESSED || event == SWOFTY_F1M_EVENT_DAY_ADVANCED ||
        event == SWOFTY_F1M_EVENT_ADVANCED || event == SWOFTY_F1M_EVENT_DEADLINE_HANDLED)
        return SWOFTY_F1M_CAP_CAREER_FLOW;
    for (std::string_view e :
         {SWOFTY_F1M_EVENT_STATE_CHANGED, SWOFTY_F1M_EVENT_CAREER_LOADED, SWOFTY_F1M_EVENT_CAREER_UNLOADED,
          SWOFTY_F1M_EVENT_WEEKEND_STAGE_CHANGED, SWOFTY_F1M_EVENT_SESSION_STARTED, SWOFTY_F1M_EVENT_SESSION_ENDED})
        if (event == e)
            return SWOFTY_F1M_CAP_GAME;
    return {};
}

const CapabilityDef *capability_def(std::string_view name)
{
    for (const auto &d : capability_defs())
        if (d.name == name)
            return &d;
    return nullptr;
}

CapabilityTable::CapabilityTable(const CapabilityTable &other)
{
    std::lock_guard<std::mutex> lock(other.m_);
    statuses_ = other.statuses_;
    offered_ = other.offered_;
    defs_ = other.defs_;
    row_missing_ = other.row_missing_;
}

CapabilityTable &CapabilityTable::operator=(const CapabilityTable &other)
{
    if (this == &other)
        return *this;
    std::scoped_lock lock(m_, other.m_);
    statuses_ = other.statuses_;
    offered_ = other.offered_;
    defs_ = other.defs_;
    row_missing_ = other.row_missing_;
    return *this;
}

Status CapabilityTable::compute_one(const CapabilityDef &d, const TableInputs &in, bool offer)
{
    Status s;
    offer = offer && in.on_demand && demandable(d.name);
    if (in.build.empty()) {
        s = Status::unavailable("build");
    } else if (in.twin && !file_guard(d.name)) {
        s = Status::unavailable("exe is not a known file");
    } else if (!in.conflict.empty()) {
        s = Status::unavailable("conflicting mod " + in.conflict);
    } else if (!offer && !in.arm.armed(armed_with(d.name))) {
        s = Status::unavailable(NOT_ARMED);
    } else if (!offer && d.name == "game" && !needs_game(in.arm)) {
        s = Status::unavailable(NO_GAME_NEEDED);
    } else if (auto held = in.held.find(d.name); held != in.held.end()) {
        s = Status::unavailable(held->second);
    } else {
        for (const auto &row : d.rows) {
            std::string why = in.row_missing ? in.row_missing(row) : std::string("not resolved");
            if (!why.empty()) {
                s = Status::unavailable(row);
                break;
            }
        }
        if (s.ok() && loader_applied(d.name)) {
            auto it = in.loader.find(d.name);
            if (it == in.loader.end())
                s = Status::unavailable("the loader did not apply it (arm.json changed after the game started, or "
                                        "an older loader)");
            else if (it->second != "ok")
                s = Status::unavailable(it->second.rfind("unavailable: ", 0) == 0 ? it->second.substr(13) : it->second);
        }
    }
    return s;
}

void CapabilityTable::compute(const TableInputs &in, const std::vector<CapabilityDef> &defs)
{
    std::vector<std::pair<std::string, Status>> out, offered;
    for (const auto &d : defs) {
        out.emplace_back(d.name, compute_one(d, in, false));
        offered.emplace_back(d.name, compute_one(d, in, true));
    }
    std::lock_guard<std::mutex> lock(m_);
    defs_ = defs;
    row_missing_ = in.row_missing;
    statuses_ = std::move(out);
    offered_ = std::move(offered);
}

std::vector<std::string> CapabilityTable::recheck(const TableInputs &in)
{
    std::vector<CapabilityDef> defs;
    std::vector<std::pair<std::string, Status>> now, offered;
    {
        std::lock_guard<std::mutex> lock(m_);
        defs = defs_;
        now = statuses_;
        offered = offered_;
    }
    // A capability taken into use while this ran keeps what use() gave it: only the entries looked at again are written.
    auto again = [&](const std::vector<std::pair<std::string, Status>> &was, bool offer) {
        std::vector<std::pair<size_t, Status>> next;
        for (size_t i = 0; i < defs.size() && i < was.size(); i++) {
            const Status &s = was[i].second;
            if (s.ok() || s.code != Code::unavailable)
                continue;
            const auto &rows = defs[i].rows;
            if (std::find(rows.begin(), rows.end(), s.reason) == rows.end())
                continue;
            if (in.row_missing && !in.row_missing(s.reason).empty())
                continue;
            // One in use only since a call took it there is not in the arm's list: it follows what is offered.
            next.emplace_back(i, compute_one(defs[i], in, offer || !in.arm.armed(armed_with(defs[i].name))));
        }
        return next;
    };
    const auto next = again(now, false), next_offered = again(offered, true);
    std::vector<std::string> looked;
    std::lock_guard<std::mutex> lock(m_);
    for (const auto &[i, s] : next)
        if (i < statuses_.size() && statuses_[i].second.reason == now[i].second.reason) {
            statuses_[i].second = s;
            looked.push_back(defs[i].name);
        }
    for (const auto &[i, s] : next_offered)
        if (i < offered_.size() && offered_[i].second.reason == offered[i].second.reason) {
            offered_[i].second = s;
            if (std::find(looked.begin(), looked.end(), defs[i].name) == looked.end())
                looked.push_back(defs[i].name);
        }
    return looked;
}

std::vector<std::pair<std::string, Status>> CapabilityTable::all() const
{
    std::lock_guard<std::mutex> lock(m_);
    return statuses_;
}

std::vector<std::pair<std::string, Status>> CapabilityTable::all_offered() const
{
    std::lock_guard<std::mutex> lock(m_);
    return offered_;
}

const Status *CapabilityTable::find(const std::vector<std::pair<std::string, Status>> &in, std::string_view name)
{
    for (const auto &[n, s] : in)
        if (n == name)
            return &s;
    return nullptr;
}

Status CapabilityTable::status(std::string_view name) const
{
    std::lock_guard<std::mutex> lock(m_);
    const Status *s = find(statuses_, name);
    return s ? *s : Status::unavailable("unknown capability " + std::string(name));
}

Status CapabilityTable::offered(std::string_view name) const
{
    std::lock_guard<std::mutex> lock(m_);
    const Status *s = find(offered_, name);
    return s ? *s : Status::unavailable("unknown capability " + std::string(name));
}

bool CapabilityTable::use(std::string_view name)
{
    const std::string_view with = armed_with(name);
    std::lock_guard<std::mutex> lock(m_);
    bool changed = false;
    for (size_t i = 0; i < statuses_.size() && i < offered_.size(); i++) {
        auto &[n, s] = statuses_[i];
        if (s.ok() || !demandable(n) || (n != SWOFTY_F1M_CAP_GAME && armed_with(n) != with))
            continue;
        if (s.reason != NOT_ARMED && s.reason != NO_GAME_NEEDED)
            continue;
        s = offered_[i].second;
        changed = true;
    }
    return changed;
}

void CapabilityTable::set_unavailable(std::string_view name, const std::string &reason)
{
    std::lock_guard<std::mutex> lock(m_);
    for (auto *list : {&statuses_, &offered_})
        for (auto &[n, s] : *list)
            if (n == name && s.ok())
                s = Status::unavailable(reason);
}

std::vector<std::string> CapabilityTable::explain_row(std::string_view row, const std::string &reason)
{
    std::lock_guard<std::mutex> lock(m_);
    std::vector<std::string> changed;
    for (auto *list : {&statuses_, &offered_})
        for (auto &[n, s] : *list)
            if (!s.ok() && s.reason == row) {
                s = Status::unavailable(reason);
                if (std::find(changed.begin(), changed.end(), n) == changed.end())
                    changed.push_back(n);
            }
    return changed;
}

std::string CapabilityTable::json() const
{
    std::lock_guard<std::mutex> lock(m_);
    swofty::json::Object o;
    for (const auto &[n, s] : offered_)
        o[n] = text(s);
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

Status CapabilityTable::check_ready(std::string_view capability, std::string_view method) const
{
    std::vector<std::string> rows;
    std::function<std::string(const std::string &)> missing;
    {
        std::lock_guard<std::mutex> lock(m_);
        const Status *s = find(statuses_, capability);
        if (!s)
            return Status::unavailable("unknown capability " + std::string(capability));
        if (!s->ok())
            return *s;
        for (const auto &d : defs_)
            if (d.name == capability)
                if (const auto *r = d.method_rows(method))
                    rows = *r;
        missing = row_missing_;
    }
    for (const auto &row : rows)
        if (!missing || !missing(row).empty())
            return Status::unavailable(row);
    return Status::good();
}

Status CapabilityTable::check_call(std::string_view capability, std::string_view method, const Arm &arm, const std::string *addon,
                                   const Grant *grant) const
{
    if (Status s = check_ready(capability, method); !s.ok())
        return s;
    bool scoped = false;
    {
        std::lock_guard<std::mutex> lock(m_);
        for (const auto &d : defs_)
            if (d.name == capability)
                scoped = d.needs_grant(method);
    }
    if (addon && !arm.allows(*addon, capability))
        return Status::refused((addon->empty()
                                    ? std::string("the call names no addon")
                                    : *addon + " did not list " + std::string(capability) + " in its native permissions"));
    if (scoped && !(grant && grant->covers(capability)))
        return Status::refused(std::string(capability) + "." + std::string(method) +
                               " needs a session grant; the launcher writes one when it starts the game for a room");
    return Status::good();
}

} // namespace f1m
