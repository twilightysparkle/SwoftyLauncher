#pragma once

#include "core/career/calendar_needs_logic.hpp"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <set>
#include <string>
#include <string_view>

namespace runtime::car_engine {

constexpr uint64_t CURSOR_ROW = 0x100;
constexpr size_t TEXT_CHARS = 0x100;
constexpr size_t LOG_LIMIT = 512;
constexpr const char *VEHICLE_ROWS = "entrants.vehicles.vehicle";

// The engine of the first car of each season's My Team base car list (custom_vehicles: myteam_ferrari and
// myteam_ferrari_2026). All three searches for a career's base car take the first car with the picked engine, so a car
// on one of these cannot be taken in another car's place.
constexpr const char *STAND_IN = "Ferrari";
constexpr const char *STAND_IN_2026 = "Ferrari_2026";

enum class Row { present, missing, unknown };

inline const char *stand_in(std::string_view car)
{
    constexpr std::string_view SEASON = "_2026";
    const bool later = car.size() >= SEASON.size() && car.substr(car.size() - SEASON.size()) == SEASON;
    return later ? STAND_IN_2026 : STAND_IN;
}

struct Miss {
    std::string car, engine;
    const char *stand_in = nullptr;
    // False when neither the car's label nor its vehicle_package reads, so the 2025 engine stands in.
    bool season_known = true;
};

// True when the car's engine has no row with a stat_id and its stand-in has one. `cursor` is the vehicle row the loader reads and
// `label` the engine label it is about to look up; neither is written.
template <class Mem> bool missing(Mem &mem, uint64_t cursor, uint64_t label, Miss &out)
{
    std::string engine;
    if (label && !mem.text(label, engine))
        engine.clear();
    if (!engine.empty() && mem.engine_row(engine) != Row::missing)
        return false;
    std::string table, row, car, package;
    if (cursor && mem.text(cursor, table) && mem.text(cursor + CURSOR_ROW, row)) {
        car = mem.field(table + "." + row, "_metadata_");
        if (car.empty())
            package = mem.field(table + "." + row, "vehicle_package");
    }
    const char *with = car_engine::stand_in(car.empty() ? package : car);
    if (mem.engine_row(with) != Row::present)
        return false;
    out.car = car.empty() ? "(unnamed)" : car;
    out.engine = engine;
    out.stand_in = with;
    out.season_known = !car.empty() || !package.empty();
    return true;
}

// The addons row-ids.json gives the car's label to: those that are on, or all of them when none is.
inline std::string owners(const ::career::calendar_needs::Owners &rows, const std::string &car,
                          const std::set<std::string> &active)
{
    std::set<std::string> all, on;
    for (const auto &[id, addons] : rows)
        for (const auto &[addon, labels] : addons) {
            if (!labels.count(car) || !::career::calendar_needs::addon_owner(addon))
                continue;
            all.insert(addon);
            if (active.count(addon))
                on.insert(addon);
        }
    std::string out;
    for (const std::string &addon : on.empty() ? all : on)
        out += (out.empty() ? "" : ", ") + addon;
    return out;
}

}
