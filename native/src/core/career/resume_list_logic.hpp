#pragma once

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <string_view>
#include <vector>

#include "core/career/career_saves_logic.hpp"
#include "core/career/dates_need_text.hpp"
#include "core/career/sponsor_need_text.hpp"
#include "core/runtime/json.hpp"

// The Resume Career list screen's logic (the launcher builds the screen at Play, see resume_list.cpp). The launcher writes
// `resume_list` into settings.json: one entry per row of the screen, in the screen's order, each with its index, its mode
// (driver or my_team), the save slot key (the slot guid as 16 hex digits, else the slot id), whether it is ready and the
// status text the row shows. A press raises the command `swofty_resume:<index>`.

namespace career::resume_list {

constexpr const char *SETTINGS_KEY = "resume_list";
constexpr const char *COMMAND_PREFIX = "swofty_resume:";
constexpr const char *LIST_ROUTE = "swofty_resume_list";
constexpr uint64_t TARGET_LIFE_MS = 15000;
constexpr const char *NEW_CAREER_ROUTE = "swofty_new_career";
constexpr uint64_t NEW_CAREER_LIFE_MS = 60000;
constexpr uint64_t SETUP_DIAG_MS = 5000;
constexpr const char *SETUP_FLOW = "career_season_setup_flow";

struct Entry {
    size_t index = 0;
    std::string key, status;
    bool my_team = false, ready = true;
    // False when the build lacks the career's own team, car or driver row: the game crashes loading it.
    bool loadable = true;
    std::string group, game_mode;
    // The addons the career lacks, when all it lacks is addons that own its race dates.
    std::string dates_without;
    size_t dates_count = 0;
    std::vector<sponsor_need::Sponsor> sponsors;
    // The missing sponsors are all that keeps the row from being ready.
    bool only_sponsors = false;
};

struct Selection {
    uint64_t id = 0, guid = 0;
};

inline std::vector<Entry> parse(std::string_view text)
{
    std::vector<Entry> out;
    json::Value doc;
    if (text.empty() || !json::parse(std::string(text), doc) || doc.type != json::Value::Obj)
        return out;
    const json::Value &list = doc[SETTINGS_KEY];
    if (list.type != json::Value::Arr)
        return out;
    for (const json::Value &e : list.a) {
        if (e["key"].type != json::Value::Str || e["key"].s.empty() || e["index"].type != json::Value::Num)
            continue;
        Entry r;
        r.index = size_t(e["index"].n);
        r.key = e["key"].s;
        r.my_team = e["mode"].str() == std::string("my_team");
        r.ready = e["ready"].type == json::Value::Bool && e["ready"].b;
        r.loadable = e["loadable"].type != json::Value::Bool || e["loadable"].b;
        r.status = e["status"].str();
        bool only_dates = true;
        for (const json::Value &a : e["addons"].a) {
            if (a["state"].str() == std::string("On"))
                continue;
            only_dates =
                only_dates && a["state"].str() == std::string("Off") && a["dates"].type == json::Value::Bool && a["dates"].b;
            r.dates_without += (r.dates_without.empty() ? "" : ", ") + std::string(a["name"].str());
            r.dates_count++;
        }
        if (!only_dates)
            r.dates_without.clear();
        r.sponsors = sponsor_need::parse(e["sponsors"]);
        r.only_sponsors = e["sponsors_only"].type == json::Value::Bool && e["sponsors_only"].b;
        r.group = e["group"].str();
        r.game_mode = e["game_mode"].str();
        out.push_back(std::move(r));
    }
    return out;
}

inline const Entry *find(const std::vector<Entry> &entries, size_t index)
{
    for (const Entry &e : entries)
        if (e.index == index)
            return &e;
    return nullptr;
}

inline bool command_index(std::string_view name, size_t &index)
{
    std::string_view p = COMMAND_PREFIX;
    if (name.size() <= p.size() || name.substr(0, p.size()) != p)
        return false;
    std::string digits(name.substr(p.size()));
    for (char c : digits)
        if (c < '0' || c > '9')
            return false;
    index = size_t(strtoull(digits.c_str(), nullptr, 10));
    return true;
}

inline bool select(const std::vector<career::saves::SlotRead> &slots, const Entry &e, Selection &sel)
{
    for (const auto &s : slots)
        if (career::saves::career_slot(s) && career::saves::slot_key(s.id, s.guid) == e.key &&
            !!(s.flags & career::saves::FLAG_MY_TEAM) == e.my_team) {
            sel = {s.id, s.guid};
            return true;
        }
    return false;
}

inline const char *continue_route(bool my_team)
{
    return my_team ? "solo_career_continue_my_team" : "solo_career_continue_driver";
}

inline bool continue_route_of(std::string_view route, bool &my_team)
{
    if (route == "solo_career_continue_driver")
        my_team = false;
    else if (route == "solo_career_continue_my_team")
        my_team = true;
    else
        return false;
    return true;
}

inline bool redirects(bool armed, size_t entries, std::string_view route, bool &my_team)
{
    return armed && entries > 0 && continue_route_of(route, my_team);
}

inline bool redirects(bool armed, size_t entries, std::string_view route, bool &my_team, bool new_career)
{
    return !new_career && redirects(armed, entries, route, my_team);
}

// The modes a career was started in during this session. The list is settings.json's, written at Play, so it cannot hold
// such a career: that mode's continue route stays with the game's own screen, which reads the save slots as they are now.
struct Started {
    bool driver = false, my_team = false;

    void loaded(bool in_my_team, bool from_slot)
    {
        if (!from_slot)
            (in_my_team ? my_team : driver) = true;
    }

    bool unlisted(bool in_my_team) const { return in_my_team ? my_team : driver; }
};

enum class Action { Load, Ask, Refuse };

inline Action press(const Entry &e)
{
    if (!e.loadable)
        return Action::Refuse;
    return e.ready ? Action::Load : Action::Ask;
}

inline std::string dialog_text(const Entry &e, std::string_view language = {})
{
    if (!e.sponsors.empty() && e.only_sponsors)
        return sponsor_need::text(e.sponsors, language);
    if (!e.dates_without.empty())
        return dates_need::lose_text(e.dates_without, e.dates_count, language) +
               (e.sponsors.empty() ? std::string() : " " + sponsor_need::text(e.sponsors, language));
    std::string out = "This career does not match this profile's add-ons (" + e.status + "). Loading it anyway can break it.";
    return e.sponsors.empty() ? out : out + " " + sponsor_need::text(e.sponsors, {});
}

constexpr const char *REFUSE_TITLE = "Career can't load";

inline std::string refuse_text(const Entry &e)
{
    return "This career needs what this profile's add-ons don't have (" + e.status +
           "). Turn on the add-on it was made with to load it.";
}

inline std::string failed_text()
{
    return "The list could not open this career. Pick it on this screen, then press Send Logs in the launcher so it can be "
           "fixed.";
}

// Shown on the Career menu, after a continue screen with no game mode for its data group was left.
inline std::string unlisted_text()
{
    return "This career couldn't be listed. Your saves are safe. Choose Driver Career or My Team, then this career's season, "
           "and select your save again. Don't start a new career. If that season isn't there, turn its add-on on in the "
           "launcher and restart the game.";
}

inline bool setup_after_press(std::string_view flow, uint64_t press_at, uint64_t now)
{
    return flow == SETUP_FLOW && press_at != 0 && now - press_at <= SETUP_DIAG_MS;
}

inline bool expired(uint64_t set_at, uint64_t now) { return now - set_at > TARGET_LIFE_MS; }

}
