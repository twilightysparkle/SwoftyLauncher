#pragma once

#include <cstddef>
#include <cstdint>
#include <string>

namespace runtime::entrant_vehicle {

constexpr uint64_t CURSOR_ROW = 0x100;
constexpr uintptr_t EMPTY_FROM_SITE = 0xc;
constexpr size_t TEXT_CHARS = 0x100;
constexpr size_t LOG_LIMIT = 64;

enum class Row { present, missing, unknown };

struct Miss {
    std::string list, entrant, vehicle;

    std::string key() const { return list + "." + entrant + "=" + vehicle; }
};

template <class Mem> bool missing(Mem &mem, uint64_t cursor, uint64_t name, Miss &out)
{
    std::string vehicle;
    if (!name || !mem.text(name, vehicle) || vehicle.empty() || mem.vehicle_row(vehicle) != Row::missing)
        return false;
    out.vehicle = vehicle;
    if (!cursor || !mem.text(cursor, out.list) || out.list.empty())
        out.list = "(unreadable)";
    if (!cursor || !mem.text(cursor + CURSOR_ROW, out.entrant) || out.entrant.empty())
        out.entrant = "(unreadable)";
    return true;
}

}
