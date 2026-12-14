#include "capabilities.hpp"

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

bool needs_game(const Arm &arm)
{
    for (const auto &c : arm.capabilities)
        if (!loader_applied(c))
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

void CapabilityTable::compute(const TableInputs &in, const std::vector<CapabilityDef> &defs)
{
    defs_ = defs;
    row_missing_ = in.row_missing;
    statuses_.clear();
    for (const auto &d : defs_) {
        Status s;
        if (in.build.empty()) {
            s = Status::unavailable("build");
        } else if (!in.conflict.empty()) {
            s = Status::unavailable("conflicting mod " + in.conflict);
        } else if (!in.arm.armed(d.name)) {
            s = Status::unavailable("not armed (no addon on asks for it)");
        } else if (d.name == "game" && !needs_game(in.arm)) {
            s = Status::unavailable(NO_GAME_NEEDED);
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
        statuses_.emplace_back(d.name, std::move(s));
    }
}

Status CapabilityTable::status(std::string_view name) const
{
    for (const auto &[n, s] : statuses_)
        if (n == name)
            return s;
    return Status::unavailable("unknown capability " + std::string(name));
}

void CapabilityTable::set_unavailable(std::string_view name, const std::string &reason)
{
    for (auto &[n, s] : statuses_)
        if (n == name && s.ok())
            s = Status::unavailable(reason);
}

std::string CapabilityTable::json() const
{
    swofty::json::Object o;
    for (const auto &[n, s] : statuses_)
        o[n] = text(s);
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

Status CapabilityTable::check_call(std::string_view capability, std::string_view method, const Arm &arm, const std::string *addon,
                                   const Grant *grant) const
{
    Status s = status(capability);
    if (!s.ok())
        return s;
    const CapabilityDef *def = nullptr;
    for (const auto &d : defs_)
        if (d.name == capability)
            def = &d;
    if (const auto *rows = def ? def->method_rows(method) : nullptr)
        for (const auto &row : *rows)
            if (!row_missing_ || !row_missing_(row).empty())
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
