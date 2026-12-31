// SPDX-License-Identifier: MIT
#pragma once
#include <atomic>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <optional>
#include <string>
#include <string_view>
#include <vector>
#include <swofty_api.h>
#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

// My Team: the loaded career's team, adopting a real grid team for the career being created, and the team's
// economy. Every call answers empty (or false) on a core without SwoftyCoreMyTeam and on a build the game calls it
// needs are not proven on.

namespace swofty::career::my_team {

constexpr uint32_t version = SWOFTY_MY_TEAM_VERSION;
constexpr uint32_t existing = SWOFTY_MY_TEAM_EXISTING;
constexpr uint32_t release_old = SWOFTY_MY_TEAM_RELEASE_OLD;

struct Team {
    uint32_t stat = 0;
    uint32_t kind = 0;
    uint32_t vehicle_stat = 0;
    uint32_t vehicle_kind = 0;
    uint32_t flags = 0;
    std::string data_group;
    std::string label;
    std::string name;
    // A created team's short name, for a new team the same string as name; empty for a database team.
    std::string short_name;
    // 0xRRGGBB; all 0 when has_colours() is false.
    uint32_t primary_colour = 0;
    uint32_t secondary_colour = 0;
    // The team's menu colour.
    uint32_t menu_colour = 0;
    bool adopted() const { return (flags & SWOFTY_MY_TEAM_EXISTING) != 0; }
    bool has_colours() const { return (flags & SWOFTY_MY_TEAM_COLOURS) != 0; }
};

namespace detail {

inline std::atomic<const SwoftyMyTeam *> &override_table()
{
    static std::atomic<const SwoftyMyTeam *> t{nullptr};
    return t;
}

inline void set_table(const SwoftyMyTeam *t) { override_table() = t; }

inline const SwoftyMyTeam *table()
{
    if (auto t = override_table().load())
        return t->version >= 1 ? t : nullptr;
#if defined(_WIN32)
    static std::atomic<const SwoftyMyTeam *> found{nullptr};
    if (auto t = found.load())
        return t;
    HMODULE core = GetModuleHandleW(L"swofty_core.dll");
    auto get = core ? reinterpret_cast<SwoftyCoreMyTeamFn>(GetProcAddress(core, "SwoftyCoreMyTeam")) : nullptr;
    const SwoftyMyTeam *t = get ? get() : nullptr;
    if (t && t->version < 1)
        t = nullptr;
    found = t;
    return t;
#else
    return nullptr;
#endif
}

inline const SwoftyMyTeamGroups *groups_table()
{
    static std::atomic<const SwoftyMyTeamGroups *> found{nullptr};
    if (auto t = found.load())
        return t;
#if defined(_WIN32)
    HMODULE core = GetModuleHandleW(L"swofty_core.dll");
    auto get = core ? reinterpret_cast<SwoftyCoreMyTeamGroupsFn>(GetProcAddress(core, "SwoftyCoreMyTeamGroups")) : nullptr;
    const SwoftyMyTeamGroups *t = get ? get() : nullptr;
    if (t && t->version < 1)
        t = nullptr;
    found = t;
    return t;
#else
    return nullptr;
#endif
}

inline const SwoftyMyTeam *table2()
{
    auto t = table();
    return t && t->version >= 2 ? t : nullptr;
}

inline std::string quote(std::string_view s)
{
    std::string out = "\"";
    for (char c : s) {
        if (c == '"' || c == '\\')
            out += '\\', out += c;
        else if (static_cast<unsigned char>(c) < 0x20) {
            static const char hex[] = "0123456789abcdef";
            out += "\\u00";
            out += hex[(c >> 4) & 0xf];
            out += hex[c & 0xf];
        } else
            out += c;
    }
    return out + "\"";
}

template <class Fn> inline std::optional<std::string> json(Fn &&fn)
{
    std::string out(4096, '\0');
    size_t len = 0;
    int r = fn(out.data(), out.size(), &len);
    if (r == SWOFTY_TOO_SMALL) {
        out.assign(len + 1, '\0');
        r = fn(out.data(), out.size(), &len);
    }
    if (r != SWOFTY_ASSET_OK || len > out.size())
        return std::nullopt;
    out.resize(len);
    return out;
}

inline int text(int (*fn)(SwoftyText), std::string_view request)
{
    return fn ? fn({request.data(), request.size()}) : SWOFTY_ASSET_UNAVAILABLE;
}

inline std::string field(const char *s, size_t cap) { return std::string(s, strnlen(s, cap)); }

}

// The core serves My Team on this build.
inline bool available()
{
    auto t = detail::table();
    return t && t->available && t->available();
}

// The loaded My Team career's team; nullopt with no My Team career loaded.
inline std::optional<Team> team()
{
    auto t = detail::table();
    SwoftyMyTeamInfo info{};
    info.size = sizeof info;
    if (!t || !t->team || t->team(&info) != SWOFTY_ASSET_OK)
        return std::nullopt;
    return Team{info.team_stat,
                info.team_kind,
                info.vehicle_stat,
                info.vehicle_kind,
                info.flags,
                detail::field(info.data_group, sizeof info.data_group),
                detail::field(info.team_label, sizeof info.team_label),
                detail::field(info.team_name, sizeof info.team_name),
                detail::field(info.team_short_name, sizeof info.team_short_name),
                info.primary_colour,
                info.secondary_colour,
                info.menu_colour};
}

// The real teams of a career data group as JSON: [{"team", "label", "name", "drivers": [{"driver", "label", "name"}]}].
inline std::optional<std::string> grid_teams(const std::string &data_group)
{
    auto t = detail::table();
    if (!t || !t->grid_teams)
        return std::nullopt;
    return detail::json([&](char *out, size_t cap, size_t *len) { return t->grid_teams(data_group.c_str(), out, cap, len); });
}

// Makes a real team the team of the My Team career being created in this wizard run. request: {"team", "teammate",
// "driver"}, each a stat id or a database label; driver (optional) is the driver the player races as, who may be off the
// team, and a teamless teammate is then seated with him in place of the team's own drivers. Call it from a wizard
// choice's pick (my_team.team_picked): it holds while the wizard holds that pick, and returns SWOFTY_ASSET_LATE outside
// one. A second call replaces the pending adoption.
inline int adopt(std::string_view request)
{
    auto t = detail::table();
    return t ? detail::text(t->adopt, request) : SWOFTY_ASSET_UNAVAILABLE;
}

inline int adopt(const std::string &team, const std::string &teammate, const std::string &driver = std::string())
{
    std::string request = "{\"team\":\"" + team + "\",\"teammate\":\"" + teammate + "\"";
    if (!driver.empty())
        request += ",\"driver\":\"" + driver + "\"";
    return adopt(std::string_view(request + "}"));
}

// The pending adoption (wizard) or the loaded career's: {"team", "teammate", "driver", "data_group", "state"}.
inline std::optional<std::string> adoption()
{
    auto t = detail::table();
    if (!t || !t->adoption)
        return std::nullopt;
    return detail::json([&](char *out, size_t cap, size_t *len) { return t->adoption(out, cap, len); });
}

inline bool clear_adoption()
{
    auto t = detail::table();
    return t && t->clear_adoption && t->clear_adoption() == SWOFTY_ASSET_OK;
}

// Opens the game's Driver Career team select (the content's grid teams, with the car preview) from the My Team
// wizard's team icons step. Call it while a wizard choice's press is handled (the career.wizard.choice event); the
// choice's own route is then not opened. request is "" or a JSON object (no fields in table version 1). When the
// player has picked a team, my_team.team_picked fires and the wizard goes on to its next step (classic drivers or
// confirm); the Driver Career teammate screen is not shown, since a My Team owner keeps both drivers. Back on the team
// select returns to the team icons step and takes the choice's option off. LATE outside a choice's press.
inline int pick_team(std::string_view request = {})
{
    auto t = detail::table();
    return t ? detail::text(t->pick_team, request) : SWOFTY_ASSET_UNAVAILABLE;
}

namespace events {

// my_team.team_picked (notify): the player picked a team in the team select pick_team opened. team and teammate are
// stat ids (0x3fff: none; the picker shows no teammate screen, so teammate is none); team_label and team_name are the
// team's database label and name. When the
// wizard no longer holds the choice's option after a pick, the core clears the adoption, chosen text and hidden tiles
// made for it and fires this again with team 0x3fff: the pick is withdrawn, nothing is left to undo.
struct TeamPicked {
    static constexpr const char *point = "my_team.team_picked";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    uint32_t team;
    uint32_t teammate;
    const char *team_label;
    const char *team_name;
};

}

// Hides (on) or shows a My Team overview tile: "owner", "background", "team", "corporate" or "race_gear". A hidden tile
// counts as done, so the tiles after it open. Call it once the team is picked (my_team.team_picked); it holds while the
// wizard holds the choice's option and the core drops it after. false: an unknown tile, no choice option held, or no
// wizard choices.
inline bool hide_setup_tile(const std::string &tile, bool on)
{
    auto t = detail::table();
    return t && t->hide_setup_tile && t->hide_setup_tile(tile.c_str(), on ? 1 : 0) == SWOFTY_ASSET_OK;
}

// Skips (on) or asks again a question of the overview's Background tile: "facilities" (the starting facility
// investment) or "car_development" (the starting car development). A skipped question takes its first card (Basic, No
// Development) as the answer and the screen goes on to the next question; the professional background and the starting
// cash always show. Same hold as hide_setup_tile. false: another name, no choice option held, or a build where the
// Background screen's hook does not install.
inline bool skip_setup_question(const std::string &question, bool on)
{
    auto t = detail::table();
    return t && t->skip_setup_question && t->skip_setup_question(question.c_str(), on ? 1 : 0) == SWOFTY_ASSET_OK;
}

// Shows text for a lng_* key while the setup of the picked team runs, for example a Background card's description
// that would not fit the team: the core sets it as a lang override for every language and clears it with the hold
// (same hold as hide_setup_tile). Empty text drops the key. false: a key that is not lng_*, no choice option held, or
// no string overrides.
inline bool setup_text(const std::string &key, const std::string &text)
{
    auto t = detail::table();
    return t && t->setup_text && t->setup_text(key.c_str(), text.c_str()) == SWOFTY_ASSET_OK;
}

// The economy of the loaded career's player team. Flow thread only (an events or on_frame callback); empty or false
// with no career loaded, in the wrong mode, or when the game did not apply a write as asked. Cash, facilities, renown
// and sponsors are My Team only; resource points work in Driver Career too (the driver's wallet).

// The bank balance Team HQ shows.
inline std::optional<int64_t> cash()
{
    auto t = detail::table();
    int64_t v = 0;
    if (!t || !t->cash || t->cash(&v) != SWOFTY_ASSET_OK)
        return std::nullopt;
    return v;
}

// A My Team reward bank transaction: a non-zero 32-bit amount, the balance clamped to 0..INT32_MAX.
inline bool add_cash(int64_t amount)
{
    auto t = detail::table();
    return t && t->add_cash && t->add_cash(amount) == SWOFTY_ASSET_OK;
}

// The spendable resource points wallet (the team's in My Team, the driver's in Driver Career).
inline std::optional<int64_t> resource_points()
{
    auto t = detail::table();
    int64_t v = 0;
    if (!t || !t->resource_points || t->resource_points(&v) != SWOFTY_ASSET_OK)
        return std::nullopt;
    return v;
}

// Through the game's wallet adjust, clamped to 0..999999; false for a wallet the game marks unlimited.
inline bool add_resource_points(int64_t amount)
{
    auto t = detail::table();
    return t && t->add_resource_points && t->add_resource_points(amount) == SWOFTY_ASSET_OK;
}

// The player team's facilities in Team HQ's terms (Phase, workforce used / cap) with every upgrade node, and every
// team's facility phases and levels (swofty_api.h has the shape).
inline std::optional<std::string> facilities()
{
    auto t = detail::table();
    if (!t || !t->facilities)
        return std::nullopt;
    return detail::json([&](char *out, size_t cap, size_t *len) { return t->facilities(out, cap, len); });
}

// {"facility": "engineering", "phase": 3} builds upgrades until Team HQ shows Phase 3; {"facility": "engineering",
// "level": 2} builds every upgrade up to node phase 2; {"complete": true} finishes the builds in progress. Returns the SWOFTY_ASSET_* code (SWOFTY_REFUSED when the game refused a build).
inline int set_facility(std::string_view request)
{
    auto t = detail::table();
    return t ? detail::text(t->set_facility, request) : SWOFTY_ASSET_UNAVAILABLE;
}

// "engineering", "personnel" or "corporate", to the Phase Team HQ shows.
inline int set_facility_phase(std::string_view facility, int phase)
{
    std::string request = "{\"facility\":\"" + std::string(facility) + "\",\"phase\":" + std::to_string(phase) + "}";
    return set_facility(request);
}

// "engineering", "personnel" or "corporate", every upgrade up to node phase 1..4.
inline int set_facility_level(std::string_view facility, int level)
{
    std::string request = "{\"facility\":\"" + std::string(facility) + "\",\"level\":" + std::to_string(level) + "}";
    return set_facility(request);
}

// Finishes what is building in one facility, or in all of them with an empty name.
inline int complete_facility_builds(std::string_view facility = {})
{
    std::string request = facility.empty() ? std::string("{\"complete\":true}")
                                           : "{\"facility\":\"" + std::string(facility) + "\",\"complete\":true}";
    return set_facility(request);
}

struct Renown {
    double points = 0;
    int32_t level = 0;
};

inline std::optional<Renown> renown()
{
    auto t = detail::table();
    Renown r;
    if (!t || !t->renown || t->renown(&r.points, &r.level) != SWOFTY_ASSET_OK)
        return std::nullopt;
    return r;
}

// As the game's renown award, clamped to 0..100000.
inline bool add_renown(double delta)
{
    auto t = detail::table();
    return t && t->add_renown && t->add_renown(delta) == SWOFTY_ASSET_OK;
}

namespace events {

// my_team.adopted (notify): the career being created was built with an adopted grid team (adopt()); team is its stat id
// and data_group the career's data group.
struct Adopted {
    static constexpr const char *point = "my_team.adopted";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    uint32_t team;
    const char *data_group;
};

}

enum class LoyaltyReason : uint32_t {
    race_weekend_primary,
    race_weekend_secondary,
    seasonal_goal,
    facility_request,
    department_event,
    activity,
};

// Loyalty for the active primary sponsor, 1..100000, as the game's loyalty award.
inline bool add_sponsor_loyalty(int32_t amount, LoyaltyReason reason = LoyaltyReason::race_weekend_primary)
{
    auto t = detail::table();
    return t && t->add_sponsor_loyalty && t->add_sponsor_loyalty(amount, static_cast<uint32_t>(reason)) == SWOFTY_ASSET_OK;
}

// The Team Principal move of the loaded My Team career (table version 2). Flow thread only.

// What switch_team did. ok false: the career is as it was and error says why; code is the SWOFTY_* result.
struct SwitchResult {
    bool ok = false;
    int code = SWOFTY_ASSET_UNAVAILABLE;
    std::string error;
    uint32_t from_team = 0, from_kind = 0, to_team = 0, to_kind = 0;
    uint32_t driver = 0;
    uint32_t released = 0;
};

namespace detail {

inline bool number_after(const std::string &json, const std::string &key, uint32_t &out, size_t from = 0)
{
    size_t at = json.find("\"" + key + "\":", from);
    if (at == std::string::npos)
        return false;
    out = static_cast<uint32_t>(strtoul(json.c_str() + at + key.size() + 3, nullptr, 10));
    return true;
}

}

// Moves the player to an AI race seat of to_team (a stat id; to_kind 0 a database team, 1 a created team): the human
// entrant row, the owner maps and the facilities' ai_auto flags change hands, so Team HQ, the bank, the resource points,
// the R&D tree, the facilities, the sponsors and the cost cap are the destination's from then on, and the old team
// keeps its own and goes back to the AI with its two drivers. flags: release_old releases every row left on the old
// team to free agency, for a team that is about to close (a slot close then finds nothing of it). The player's driver
// is the destination's seat 0 driver (seat 1 when seat 0 has no car); car numbers stay with their drivers. A refused
// move leaves the career as it was. nullopt: no core with the move, or called off the flow thread.
inline std::optional<SwitchResult> switch_team(uint32_t to_team, uint32_t flags = 0, uint32_t to_kind = 0)
{
    auto t = detail::table2();
    if (!t || !t->switch_team)
        return std::nullopt;
    std::string out(2048, '\0');
    size_t len = 0;
    int r = t->switch_team(to_team, to_kind, flags, out.data(), out.size(), &len);
    if (r == SWOFTY_ASSET_UNAVAILABLE)
        return std::nullopt;
    out.resize(len < out.size() ? len : 0);
    SwitchResult res;
    res.code = r;
    res.ok = r == SWOFTY_ASSET_OK;
    size_t e = out.find("\"error\":\"");
    if (e != std::string::npos) {
        size_t b = e + 9, end = out.find('"', b);
        res.error = out.substr(b, end == std::string::npos ? std::string::npos : end - b);
    }
    size_t from = out.find("\"from\":"), to = out.find("\"to\":");
    if (from != std::string::npos) {
        detail::number_after(out, "team", res.from_team, from);
        detail::number_after(out, "kind", res.from_kind, from);
    }
    if (to != std::string::npos) {
        detail::number_after(out, "team", res.to_team, to);
        detail::number_after(out, "kind", res.to_kind, to);
    }
    detail::number_after(out, "driver", res.driver);
    detail::number_after(out, "released", res.released);
    return res;
}

// A Team Principal offer: the team (a stat id), its kind (0 a database team), the name and a line of context the
// popup shows (empty: the core's name for the team and no line).
struct Offer {
    uint32_t team = 0;
    uint32_t kind = 0;
    std::string name;
    std::string line;
};

struct Offers {
    std::string title;
    std::string text;
    bool forced = false;
    uint32_t flags = 0;
    std::vector<Offer> offers;
};

// Shows the offers in the game's own confirm popup, one at a time with the whole list in its text: Accept signs the
// offer on screen (switch_team with flags), the other button moves to the next offer. With forced there is no way out:
// the offers come round again until one is accepted; without it the last offer's other button is "Stay" and ends the
// event. Returns the SWOFTY_* result (SWOFTY_ASSET_OK once queued); *token, when given, is the id my_team.offer_result
// carries. One set of offers at a time (SWOFTY_ASSET_LATE while one is open). Flow thread only.
inline int offers(const Offers &request, uint32_t *token = nullptr)
{
    auto t = detail::table2();
    if (!t || !t->offers)
        return SWOFTY_ASSET_UNAVAILABLE;
    std::string j = "{\"title\":" + detail::quote(request.title) + ",\"text\":" + detail::quote(request.text) +
                    ",\"forced\":" + (request.forced ? "true" : "false") + ",\"flags\":" + std::to_string(request.flags) +
                    ",\"offers\":[";
    for (size_t i = 0; i < request.offers.size(); ++i) {
        const Offer &o = request.offers[i];
        j += (i ? "," : "") + std::string("{\"team\":") + std::to_string(o.team) + ",\"kind\":" + std::to_string(o.kind) +
             ",\"name\":" + detail::quote(o.name) + ",\"line\":" + detail::quote(o.line) + "}";
    }
    j += "]}";
    return t->offers({j.data(), j.size()}, token);
}

namespace events {

// my_team.team_switched (notify): the player moved to another team, by switch_team or an accepted offer.
struct TeamSwitched {
    static constexpr const char *point = "my_team.team_switched";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    uint32_t from_team, from_kind;
    uint32_t to_team, to_kind;
    uint32_t flags;
    uint32_t released;
};

enum class OfferOutcome : uint32_t { switched = 0, dismissed = 1, failed = 2, unavailable = 3 };

// my_team.offer_result (notify): the offers popup ended. token is the id offers() gave. switched: team and kind are the
// team the player now runs. dismissed: a voluntary event the player left (team is 0x3fff). failed: the accepted move
// was refused three times; code and message say why. unavailable: the game could not show the popup; a forced event
// then signs its first offer by itself, so it reports switched or failed, and only a voluntary one reports unavailable.
struct OfferResult {
    static constexpr const char *point = "my_team.offer_result";
    static constexpr uint32_t version = 1;
    uint32_t size, payload_version;
    uint32_t token;
    uint32_t outcome;
    uint32_t team;
    uint32_t kind;
    int32_t code;
    const char *message;
};

}

// Cash with its sub-accounts and recent transactions, resource points, renown, facility levels, sponsors and the cost
// cap, as one JSON object (null for a part the mode does not have).
inline std::optional<std::string> snapshot()
{
    auto t = detail::table();
    if (!t || !t->snapshot)
        return std::nullopt;
    return detail::json([&](char *out, size_t cap, size_t *len) { return t->snapshot(out, cap, len); });
}


// Every career data group a My Team career can run on, as JSON: [{"group", "mode", "content", "owner", "stock"}]. The
// stock My Team career comes first (stock true, content "game"), then each My Team content an addon registered
// (content::add with careers my_team or both), in registration order. nullopt on a core without the call.
inline std::optional<std::string> groups()
{
    const SwoftyMyTeamGroups *t = detail::groups_table();
    if (!t || !t->groups)
        return std::nullopt;
    return detail::json([&](char *out, size_t cap, size_t *len) { return t->groups(out, cap, len); });
}

}
