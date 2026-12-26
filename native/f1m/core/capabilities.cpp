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
           capability == "string.guard";
}

bool file_guard(std::string_view capability)
{
    return capability == "track.guard" || capability == "heap.guard" || capability == "sql.guard";
}

// The capability an addon asks for to have this one, which is only reported.
static std::string_view armed_with(std::string_view capability)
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

bool needs_game(const Arm &arm)
{
    for (const auto &c : arm.capabilities)
        if (!standalone(c))
            return true;
    return false;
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
    defs_ = other.defs_;
    row_missing_ = other.row_missing_;
}

CapabilityTable &CapabilityTable::operator=(const CapabilityTable &other)
{
    if (this == &other)
        return *this;
    std::scoped_lock lock(m_, other.m_);
    statuses_ = other.statuses_;
    defs_ = other.defs_;
    row_missing_ = other.row_missing_;
    return *this;
}

Status CapabilityTable::compute_one(const CapabilityDef &d, const TableInputs &in)
{
    Status s;
    if (in.build.empty()) {
        s = Status::unavailable("build");
    } else if (in.twin && !file_guard(d.name)) {
        s = Status::unavailable("exe is not a known file");
    } else if (!in.conflict.empty()) {
        s = Status::unavailable("conflicting mod " + in.conflict);
    } else if (!in.arm.armed(armed_with(d.name))) {
        s = Status::unavailable("not armed (no addon on asks for it)");
    } else if (d.name == "game" && !needs_game(in.arm)) {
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
    std::vector<std::pair<std::string, Status>> out;
    for (const auto &d : defs)
        out.emplace_back(d.name, compute_one(d, in));
    std::lock_guard<std::mutex> lock(m_);
    defs_ = defs;
    row_missing_ = in.row_missing;
    statuses_ = std::move(out);
}

std::vector<std::string> CapabilityTable::recheck(const TableInputs &in)
{
    std::vector<CapabilityDef> defs;
    std::vector<std::pair<std::string, Status>> now;
    {
        std::lock_guard<std::mutex> lock(m_);
        defs = defs_;
        now = statuses_;
    }
    std::vector<std::string> looked;
    std::vector<std::pair<std::string, Status>> next = now;
    for (size_t i = 0; i < defs.size() && i < now.size(); i++) {
        if (now[i].second.ok() || now[i].second.code != Code::unavailable)
            continue;
        const auto &rows = defs[i].rows;
        if (std::find(rows.begin(), rows.end(), now[i].second.reason) == rows.end())
            continue;
        if (in.row_missing && !in.row_missing(now[i].second.reason).empty())
            continue;
        next[i].second = compute_one(defs[i], in);
        looked.push_back(defs[i].name);
    }
    std::lock_guard<std::mutex> lock(m_);
    statuses_ = std::move(next);
    return looked;
}

std::vector<std::pair<std::string, Status>> CapabilityTable::all() const
{
    std::lock_guard<std::mutex> lock(m_);
    return statuses_;
}

Status CapabilityTable::status(std::string_view name) const
{
    std::lock_guard<std::mutex> lock(m_);
    return status_locked(name);
}

Status CapabilityTable::status_locked(std::string_view name) const
{
    for (const auto &[n, s] : statuses_)
        if (n == name)
            return s;
    return Status::unavailable("unknown capability " + std::string(name));
}

void CapabilityTable::set_unavailable(std::string_view name, const std::string &reason)
{
    std::lock_guard<std::mutex> lock(m_);
    for (auto &[n, s] : statuses_)
        if (n == name && s.ok())
            s = Status::unavailable(reason);
}

std::vector<std::string> CapabilityTable::explain_row(std::string_view row, const std::string &reason)
{
    std::lock_guard<std::mutex> lock(m_);
    std::vector<std::string> changed;
    for (auto &[n, s] : statuses_)
        if (!s.ok() && s.reason == row) {
            s = Status::unavailable(reason);
            changed.push_back(n);
        }
    return changed;
}

std::string CapabilityTable::json() const
{
    std::lock_guard<std::mutex> lock(m_);
    swofty::json::Object o;
    for (const auto &[n, s] : statuses_)
        o[n] = text(s);
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

Status CapabilityTable::check_call(std::string_view capability, std::string_view method, const Arm &arm, const std::string *addon,
                                   const Grant *grant) const
{
    Status s;
    CapabilityDef def_copy;
    const CapabilityDef *def = nullptr;
    std::function<std::string(const std::string &)> missing;
    {
        std::lock_guard<std::mutex> lock(m_);
        s = status_locked(capability);
        for (const auto &d : defs_)
            if (d.name == capability) {
                def_copy = d;
                def = &def_copy;
            }
        missing = row_missing_;
    }
    if (!s.ok())
        return s;
    if (const auto *rows = def ? def->method_rows(method) : nullptr)
        for (const auto &row : *rows)
            if (!missing || !missing(row).empty())
                return Status::unavailable(row);
    if (addon && !arm.allows(*addon, capability))
        return Status::refused((addon->empty()
                                    ? std::string("the call names no addon")
                                    : *addon + " did not list " + std::string(capability) + " in its native permissions"));
    if (def && def->needs_grant(method) && !(grant && grant->covers(capability)))
        return Status::refused(std::string(capability) + "." + std::string(method) +
                               " needs a session grant; the launcher writes one when it starts the game for a room");
    return Status::good();
}

} // namespace f1m
