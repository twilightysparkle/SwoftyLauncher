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

constexpr uint32_t EMPTY_REF = 0x3fff0000;
// The track data reader's call of the vehicle lookup, with where its E8 is, where the call's displacement is, and how
// long the call is.
constexpr const char *TRACK_CALL = "48 8B 50 48 4C 89 E1 E8 ?? ?? ?? ?? 8B 84 24 10 04 00 00 89 87 68 02 00 00";
constexpr int TRACK_CALL_AT = 7;
constexpr int TRACK_CALL_DISP_AT = 8;
constexpr int TRACK_CALL_LEN = 5;
constexpr int TRACK_CALL_END = 12;
// The two safety cars of the game's own database, the values its tracks name.
constexpr const char *STOCK_SAFETY_CARS[] = {"safety_car_mercedes", "safety_car_aml"};

// The lookup's read of the found row's stat_id slot, and where its "mov rax, [rax]" is in the pattern. A name with no
// row reads the table's end slot here.
constexpr const char *STAT_READ =
    "48 B8 76 65 68 69 63 6C 65 00 48 89 84 24 20 01 00 00 31 DB 48 8D 4C 24 20 48 8D BC 24 28 02 00 00 48 89 FA 45 31 C9 E8 ?? "
    "?? ?? ?? 48 8D 15 ?? ?? ?? ?? 48 89 F9 45 31 C0 E8 ?? ?? ?? ?? 48 8B 00 48 85 C0 74 04 0F B7 58 08";
constexpr int STAT_READ_AT = 62;
constexpr uintptr_t STAT_ID = 8;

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

// Whether the game's read of the stat_id at `slot` would fault. An empty slot does not: the game gives id 0 for it.
template <class Mem> bool faults(Mem &mem, uint64_t slot)
{
    uint64_t value = 0;
    return !mem.u64(slot, value) || (value && !mem.readable(value + STAT_ID, sizeof(uint16_t)));
}

template <class Mem> const char *stock_car(Mem &mem)
{
    for (const char *car : STOCK_SAFETY_CARS)
        if (mem.vehicle_row(car) == Row::present)
            return car;
    return nullptr;
}

}
