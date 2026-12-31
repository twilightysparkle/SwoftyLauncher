#pragma once
#include <cstddef>
#include <cstdint>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>

#include <swofty/json.hpp>

#include "core/career/calendar_needs_logic.hpp"

// Which addons own the drivers on a career's grid, so the launcher can say which to turn on. The career's entrant rows
// keep a driver's stat id whether or not its addon is on, and the install's ids.json and row-ids.json keep the id each
// addon's driver was given, so a career loaded without them still names them.

namespace career::grid_needs {

inline constexpr size_t MAX_ENTRANTS = 0x1000;
inline constexpr uint32_t NO_KEY = 0x3fff;
inline constexpr std::string_view REGISTRY = "driver.identity";
inline constexpr std::string_view ROWS = "entrants.drivers.driver";

// Where CareerEntity holds its entrants, and an EntrantRecord its driver key and vehicle.
struct Entrants {
    size_t begin, end, size, driver, vehicle;
};

// The stat ids of the database drivers who have a car. Nothing when any of it does not read: part of a grid would say
// an addon has left it.
template <class Read> std::optional<std::set<int64_t>> drivers(uintptr_t entity, const Entrants &layout, Read &&read)
{
    uint64_t begin = 0, end = 0;
    if (!entity || !read(entity + layout.begin, begin) || !read(entity + layout.end, end) || end <= begin ||
        !calendar_needs::pointer(begin) || (end - begin) % layout.size || (end - begin) / layout.size > MAX_ENTRANTS)
        return std::nullopt;
    std::set<int64_t> out;
    for (uint64_t at = begin; at < end; at += layout.size) {
        uint32_t driver = 0, vehicle = 0;
        if (!read(uintptr_t(at) + layout.driver, driver) || !read(uintptr_t(at) + layout.vehicle, vehicle))
            return std::nullopt;
        // A custom driver's key has a kind byte, on the stat id of a real driver.
        if ((vehicle >> 16) != NO_KEY && !(driver & 0xff) && (driver >> 16) != NO_KEY)
            out.insert(int64_t(driver >> 16));
    }
    return out;
}

// The owners ids.json keeps for the registry's ids, those the career was pinned to first.
inline calendar_needs::Owners registry_owners(const std::string &ids_json, std::string_view career)
{
    calendar_needs::Owners out;
    swofty::json::Error e;
    const swofty::json::Value doc = swofty::json::parse(ids_json, &e);
    if (!e.ok())
        return out;
    auto take = [&](const swofty::json::Value &records) {
        calendar_needs::Owners found;
        if (const swofty::json::Object *o = records.if_object())
            for (const auto &[name, v] : *o) {
                size_t cut = name.find('/');
                const swofty::json::Value &id = v.is_object() ? v["id"] : v;
                if (cut != std::string::npos && id.is_int())
                    found[id.as_int()][std::string(name.substr(0, cut))].insert(std::string(name.substr(cut + 1)));
            }
        for (auto &[id, owners] : found)
            out.try_emplace(id, std::move(owners));
    };
    take(doc["careers"][career][REGISTRY]);
    take(doc["ids"][REGISTRY]);
    return out;
}

// The addons of the grid's drivers. An id the registry gave is its addon's; any other is looked up in the added rows.
// An id neither names is the game's own.
inline std::set<std::string> addons(const std::set<int64_t> &grid, const calendar_needs::Owners &registry,
                                    const calendar_needs::Owners &rows, const std::set<std::string> &active)
{
    std::set<std::string> out;
    for (int64_t id : grid)
        calendar_needs::add_owners(out, registry.count(id) ? registry : rows, id, active);
    return out;
}

}
