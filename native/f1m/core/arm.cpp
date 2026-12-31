#include "arm.hpp"

#include <algorithm>

#include <swofty/json.hpp>

#include "sites.h"

namespace f1m {

namespace {

bool hex(std::string_view s, size_t len)
{
    return s.size() == len && std::all_of(s.begin(), s.end(), [](char c) {
               return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
           });
}

std::string lower(std::string_view s)
{
    std::string out(s);
    for (char &c : out)
        if (c >= 'A' && c <= 'Z')
            c = static_cast<char>(c - 'A' + 'a');
    return out;
}

bool strings(const swofty::json::Value &v, std::vector<std::string> &out)
{
    const auto *a = v.if_array();
    if (!a)
        return false;
    for (const auto &e : *a) {
        if (!e.is_string())
            return false;
        auto s = std::string(e.as_string());
        if (!s.empty() && std::find(out.begin(), out.end(), s) == out.end())
            out.push_back(std::move(s));
    }
    return true;
}

bool contains(const std::vector<std::string> &list, std::string_view s)
{
    return std::find(list.begin(), list.end(), s) != list.end();
}

const std::vector<std::string> &session_scoped()
{
    static const std::vector<std::string> names = [] {
        std::vector<std::string> n;
        for (const auto &c : SWOFTY_F1M_CAP_ROWS)
            if (std::string_view(c.session) != "-")
                n.emplace_back(c.name);
        return n;
    }();
    return names;
}

} // namespace

bool Arm::armed(std::string_view capability) const
{
    return capability == "game" ? !capabilities.empty() : contains(capabilities, capability);
}

bool Arm::allows(std::string_view addon, std::string_view capability) const
{
    for (const auto &[id, caps] : addons)
        if (id == addon)
            return capability == "game" ? !caps.empty() : contains(caps, capability);
    return false;
}

std::optional<Arm> parse_arm(std::string_view text, std::string *why)
{
    auto fail = [&](std::string w) -> std::optional<Arm> {
        if (why)
            *why = std::move(w);
        return std::nullopt;
    };
    swofty::json::Error err;
    const swofty::json::Value doc = swofty::json::parse(text, &err);
    if (!err.ok())
        return fail("not JSON: " + err.message);
    if (!doc.is_object())
        return fail("not a JSON object");
    if (doc["schema"].as_int(-1) != 1)
        return fail("schema is not 1");
    Arm arm;
    arm.exe_sha256 = lower(doc["exe_sha256"].as_string());
    if (!hex(arm.exe_sha256, 64))
        return fail("exe_sha256 is not 64 hex digits");
    if (!strings(doc["capabilities"], arm.capabilities))
        return fail("capabilities is not a list of names");
    if (const auto *addons = doc["addons"].if_object()) {
        for (const auto &[id, caps] : *addons) {
            std::vector<std::string> names;
            if (!strings(caps, names))
                return fail("addons." + id + " is not a list of names");
            arm.addons.emplace_back(id, std::move(names));
        }
    } else if (!doc["addons"].is_null()) {
        return fail("addons is not an object");
    }
    arm.backups = std::string(doc["backups"].as_string());
    if (const auto *slots = doc["track_slots"].if_array()) {
        for (const auto &s : *slots) {
            int64_t id = s["id"].as_int(-1), base = s["base"].as_int(0);
            if (id >= TRACK_AI_TABLE && id <= 127 && base >= 1 && base < TRACK_AI_TABLE)
                arm.track_bases.emplace_back(id, base);
        }
    }
    return arm;
}

bool Grant::covers(std::string_view capability) const { return contains(capabilities, capability); }

const char *grant_state_name(GrantState s)
{
    switch (s) {
    case GrantState::none:
        return "none";
    case GrantState::fresh:
        return "fresh";
    case GrantState::unreadable:
        return "unreadable";
    case GrantState::other_schema:
        return "other schema";
    case GrantState::bad_nonce:
        return "bad nonce";
    case GrantState::bad_window:
        return "bad window";
    case GrantState::expired:
        return "expired";
    case GrantState::ahead:
        return "written ahead of this game's clock";
    }
    return "unreadable";
}

GrantRead read_grant(std::optional<std::string_view> text, int64_t now)
{
    GrantRead r;
    if (!text) {
        r.why = "no session.json: a plain start, no session-scoped capability";
        return r;
    }
    auto set = [&](GrantState s, std::string why) {
        r.state = s;
        r.why = std::move(why);
        return r;
    };
    swofty::json::Error err;
    const swofty::json::Value doc = swofty::json::parse(*text, &err);
    if (!err.ok() || !doc.is_object())
        return set(GrantState::unreadable, "session.json is not a JSON object");
    if (doc["schema"].as_int(-1) != 1)
        return set(GrantState::other_schema, "session.json has a schema this core does not read");
    Grant g;
    g.nonce = lower(doc["nonce"].as_string());
    if (!hex(g.nonce, 32))
        return set(GrantState::bad_nonce, "session.json's nonce is not 32 hex digits");
    if (!doc["issued"].is_int() || !doc["expires"].is_int())
        return set(GrantState::bad_window, "session.json has no issued and expires times");
    g.issued = doc["issued"].as_int();
    g.expires = doc["expires"].as_int();
    if (g.expires <= g.issued || g.expires - g.issued > GRANT_LIFE + GRANT_SKEW)
        return set(GrantState::bad_window, "session.json's time window is not one the launcher writes");
    if (g.issued > now + GRANT_SKEW)
        return set(GrantState::ahead, "session.json was written after this game started");
    if (g.expires <= now)
        return set(GrantState::expired, "session.json expired");
    std::vector<std::string> named;
    if (!doc["capabilities"].is_null() && !strings(doc["capabilities"], named))
        return set(GrantState::unreadable, "session.json's capabilities is not a list of names");
    std::string ignored;
    for (auto &c : named) {
        if (contains(session_scoped(), c))
            g.capabilities.push_back(std::move(c));
        else
            ignored += (ignored.empty() ? "" : ", ") + c;
    }
    g.log = std::string(doc["log"].as_string());
    g.room = std::string(doc["room"].as_string());
    r.state = GrantState::fresh;
    r.grant = std::move(g);
    r.why = r.grant.capabilities.empty() ? "a fresh session with no session-scoped capability" : "a fresh session grant";
    if (!ignored.empty())
        r.why += "; ignored names that are not session-scoped: " + ignored;
    return r;
}

} // namespace f1m
