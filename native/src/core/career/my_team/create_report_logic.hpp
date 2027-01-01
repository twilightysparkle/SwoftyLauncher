#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <optional>
#include <string>
#include <vector>

// What the creation report says from plain values (adopt.cpp reads them; native/test/my_team_adopt_test.cpp).
//
// Career_MyTeamSetup_CreateTeamAndVehicle ends without the player's row, and without an error, when no stock My Team car
// has the picked engine or the player's driver is not in the game's driver table. Game_CareerSetup_BuildEntrants leaves
// the player out when his driver is a game database driver (kind 0) with no row in the entrant list. A value that did
// not read is nullopt, never "no". Drivers are written as keys, not names.
namespace career::my_team::create_report {

constexpr uint8_t NO_ENGINE = 0xff;

inline constexpr const char *BROKEN_TITLE = "This career is broken";
inline constexpr const char *BROKEN_BODY =
    "The game made this My Team career without a player, and it can crash at Team HQ. Do not carry on with it: delete it "
    "and start a new career.";

struct Facts {
    std::optional<uint8_t> engine;
    std::optional<std::vector<uint8_t>> stock_engines;
    size_t stock_cars = 0;
    std::optional<uint32_t> driver;
    std::optional<bool> driver_listed;
    std::optional<bool> row_before, row_after;
    std::optional<size_t> rows_before, rows_after, humans;
};

inline std::optional<bool> stock_match(const Facts &f)
{
    if (!f.engine)
        return std::nullopt;
    if (*f.engine == NO_ENGINE)
        return false;
    if (!f.stock_engines)
        return std::nullopt;
    for (uint8_t e : *f.stock_engines)
        if (e == *f.engine)
            return true;
    // A stock car whose engine did not read may be the one that matches.
    if (f.stock_engines->size() < f.stock_cars)
        return std::nullopt;
    return false;
}

inline const char *word(const std::optional<bool> &v) { return !v ? "unread" : *v ? "yes" : "no"; }

inline std::string number(const std::optional<size_t> &v) { return v ? std::to_string(*v) : "unread"; }

inline std::string key(const std::optional<uint32_t> &v)
{
    if (!v)
        return "unread";
    char hex[16];
    std::snprintf(hex, sizeof hex, "%08x", *v);
    return hex;
}

inline std::string engine(const Facts &f)
{
    if (!f.engine)
        return "unread";
    return *f.engine == NO_ENGINE ? "none picked" : std::to_string(*f.engine);
}

inline std::string stock(const Facts &f)
{
    if (!f.stock_engines)
        return "unread";
    std::string out;
    for (uint8_t e : *f.stock_engines)
        out += (out.empty() ? "" : " ") + std::to_string(e);
    out = std::to_string(f.stock_cars) + " with engines [" + out + "]";
    if (size_t unread = f.stock_cars - f.stock_engines->size())
        out += ", " + std::to_string(unread) + " unread";
    return out;
}

inline std::string line(const Facts &f)
{
    return "engine " + engine(f) + ", stock My Team car with it: " + word(stock_match(f)) + " (" + stock(f) + "); driver " +
           key(f.driver) + ", in the driver table: " + word(f.driver_listed) + ", has an entrant row: " + word(f.row_before) +
           " before, " + word(f.row_after) + " after; entrant rows " + number(f.rows_before) + " before, " +
           number(f.rows_after) + " after, human rows " + number(f.humans);
}

inline bool broken(const Facts &f) { return f.humans && *f.humans == 0; }

inline const char *cause(const Facts &f)
{
    if (f.engine && *f.engine == NO_ENGINE)
        return "no engine was picked";
    if (auto match = stock_match(f); match && !*match)
        return "no stock My Team car has the picked engine";
    if (f.driver_listed && !*f.driver_listed)
        return "the player's driver is not in the driver table";
    if (f.driver && (*f.driver & 0xff) == 0 && f.row_after && !*f.row_after)
        return "the player's driver has no row in the entrant list";
    return "cause not found";
}

} // namespace career::my_team::create_report
