#pragma once
#include <cstdint>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <vector>

#include <swofty/json.hpp>

#include "core/career/hub_calendar_logic.hpp"
#include "core/guards/tracks/track_list_guard_logic.hpp"

// Which addons own the entries of a career's calendar, so the career index lists them as needs. A race weekend's
// activity row and a track keep the ids the install's row-ids.json gives the rows an addon adds; the game drops a saved
// race date whose activity row is gone, so the career needs that addon. A row an addon copies with its own stat_id
// (stat_id "keep") is in no list and names no owner.

namespace career::calendar_needs {

inline constexpr std::string_view ACTIVITY_ROWS = "schedule.activities.activity_race_weekend";
inline constexpr std::string_view TRACK_ROWS = "tracks.Track";
inline constexpr uintptr_t DEF_ID = 0x8;

// Whether `p` can be a pointer to one of the game's objects or arrays.
inline bool pointer(uint64_t p) { return p >= 0x10000 && p < 0x800000000000 && !(p & 7); }

// The activity ids of the race weekends on every driver and team calendar of the championship's season. Nothing when
// any of it does not read or is not what a calendar holds: part of a calendar would say an addon owns none of it.
template <class Read> std::optional<std::set<uint16_t>> weekend_ids(uintptr_t component, Read &&read)
{
    namespace tl = runtime::track_list_guard;
    namespace hc = runtime::hub_calendar;
    std::set<uint16_t> out;
    if (!component)
        return out;
    // The array of `stride` byte records whose begin and end are at `begin_at` and `end_at`; an empty one is zero long.
    auto array = [&](uintptr_t begin_at, uintptr_t end_at, size_t stride, size_t most, uint64_t &begin, uint64_t &end) {
        if (!read(begin_at, begin) || !read(end_at, end))
            return false;
        return begin == end || (pointer(begin) && end > begin && !((end - begin) % stride) && (end - begin) / stride <= most);
    };
    uint64_t sb = 0, se = 0;
    uint32_t index = 0;
    if (!array(component + tl::SEASONS_BEGIN, component + tl::SEASONS_END, tl::SEASON_RECORD, tl::MAX_SEASONS, sb, se))
        return std::nullopt;
    if (sb == se)
        return out;
    if (!read(component + tl::SEASON_INDEX, index) || index >= (se - sb) / tl::SEASON_RECORD)
        return std::nullopt;
    uintptr_t season = uintptr_t(sb) + index * tl::SEASON_RECORD;
    auto walk = [&](uintptr_t begin_at, uintptr_t end_at, size_t stride) {
        uint64_t cb = 0, ce = 0;
        if (!array(season + begin_at, season + end_at, stride, tl::MAX_CALENDARS, cb, ce))
            return false;
        for (uint64_t calendar = cb; calendar < ce; calendar += stride) {
            uint64_t ab = 0, ae = 0;
            if (!array(calendar + tl::ACTIVITIES_BEGIN, calendar + tl::ACTIVITIES_END, tl::ACTIVITY_SLOT, tl::MAX_ACTIVITIES, ab,
                       ae))
                return false;
            for (uint64_t slot = ab; slot < ae; slot += tl::ACTIVITY_SLOT) {
                uint64_t activity = 0, def = 0;
                uint8_t type = 0;
                uint16_t id = 0;
                if (!read(slot + tl::SLOT_ACTIVITY, activity))
                    return false;
                if (!activity)
                    continue;
                if (!pointer(activity) || !read(activity + tl::ACTIVITY_DEF, def))
                    return false;
                if (!def)
                    continue;
                if (!pointer(def) || !read(def + tl::DEF_TYPE, type))
                    return false;
                if (type != tl::RACE_WEEKEND)
                    continue;
                if (!read(def + DEF_ID, id))
                    return false;
                out.insert(id);
            }
        }
        return true;
    };
    if (!walk(tl::DRIVER_CALENDARS_BEGIN, tl::DRIVER_CALENDARS_END, tl::DRIVER_CALENDAR) ||
        !walk(hc::TEAM_CALENDARS_BEGIN, hc::TEAM_CALENDARS_END, hc::TEAM_CALENDAR_SIZE))
        return std::nullopt;
    return out;
}

// Whether a calendar with `weekends` race weekends is whole enough to say an addon owns none of it. A partly built one
// has fewer than the championship has rounds; with no rounds read there is nothing to hold it against.
inline bool may_remove(size_t weekends, size_t rounds) { return rounds && weekends >= rounds; }

struct Session {
    std::string profile;
    std::set<std::string> active;
};

// The profile and the addons that are on, from the session's settings.json.
inline Session session_of(std::string_view settings)
{
    Session s;
    swofty::json::Error e;
    const swofty::json::Value doc = swofty::json::parse(settings, &e);
    if (!e.ok() || !doc.is_object())
        return s;
    s.profile = std::string(doc["profile"].as_string());
    const swofty::json::Array *list = doc[doc.contains("addons") ? "addons" : "mods"].if_array();
    if (list)
        for (const swofty::json::Value &a : *list)
            if (!a["id"].as_string().empty() && (!a["enabled"].is_bool() || a["enabled"].as_bool()))
                s.active.insert(std::string(a["id"].as_string()));
    return s;
}

using Owners = std::map<int64_t, std::set<std::string>>;

// The owners of each id of `table` in row-ids.json, keys "<addon>/<table>/<label>", with the profile's own ids in
// place of the install's for the rows it moved. Nothing when the file does not read.
inline std::optional<Owners> row_owners(std::string_view row_ids, const std::string &profile, std::string_view table)
{
    Owners out;
    swofty::json::Error e;
    const swofty::json::Value doc = swofty::json::parse(row_ids, &e);
    if (!e.ok() || !doc.is_object() || !doc["rows"].is_object())
        return std::nullopt;
    std::map<std::string, int64_t> rows;
    auto take = [&](const swofty::json::Value &from) {
        if (const swofty::json::Object *o = from.if_object())
            for (const auto &[key, kept] : *o)
                if (kept["id"].is_int())
                    rows[std::string(key)] = kept["id"].as_int();
    };
    take(doc["rows"]);
    take(doc["profiles"][profile]["rows"]);
    for (const auto &[key, id] : rows) {
        size_t cut = key.find('/');
        if (cut == std::string::npos)
            continue;
        std::string_view rest = std::string_view(key).substr(cut + 1);
        if (rest.size() > table.size() && rest.substr(0, table.size()) == table && rest[table.size()] == '/')
            out[id].insert(key.substr(0, cut));
    }
    return out;
}

inline bool addon_owner(const std::string &id) { return !id.empty() && id != "game" && id != "swofty.core"; }

// Adds the owners of `id` to `out`: of several, only those that are on.
inline void add_owners(std::set<std::string> &out, const Owners &owners, int64_t id, const std::set<std::string> &active)
{
    auto it = owners.find(id);
    if (it == owners.end())
        return;
    std::set<std::string> on;
    for (const std::string &a : it->second)
        if (active.count(a))
            on.insert(a);
    for (const std::string &a : on.empty() ? it->second : on)
        if (addon_owner(a))
            out.insert(a);
}

}
