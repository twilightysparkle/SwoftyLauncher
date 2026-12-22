#pragma once

#include "core/guards/tracks/gp_weekend_track_logic.hpp"

#include <swofty/game.hpp>
#include <swofty/mem.hpp>

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace runtime::gp_weekend_track {

constexpr uintptr_t CAREER_TRACK_DATA = 0xf58;
constexpr uintptr_t TRACK_DATA_ITEMS_BEGIN = 0x28;
constexpr uintptr_t TRACK_DATA_ITEMS_END = 0x30;
constexpr uintptr_t ITEM_STRIDE = 0x10;
constexpr uintptr_t ITEM_RECORD = 0x8;
constexpr uintptr_t RECORD_NAME = 0xd0;

inline bool item_vector(uintptr_t data, uintptr_t &begin, std::size_t &count)
{
    uintptr_t end = 0;
    if (!swofty::mem::object_like(data) || !swofty::mem::read(data + TRACK_DATA_ITEMS_BEGIN, begin) ||
        !swofty::mem::read(data + TRACK_DATA_ITEMS_END, end) || end < begin || (end - begin) % ITEM_STRIDE ||
        (end - begin) / ITEM_STRIDE > MAX_ITEMS)
        return false;
    count = (end - begin) / ITEM_STRIDE;
    return true;
}

inline uintptr_t item_record(uintptr_t begin, std::size_t count, std::size_t i)
{
    uintptr_t record = 0;
    return i < count && swofty::mem::read(begin + i * ITEM_STRIDE + ITEM_RECORD, record) ? record : 0;
}

inline std::vector<Item> read_items(uintptr_t begin, std::size_t count)
{
    std::vector<Item> out(count);
    for (std::size_t i = 0; i < count; ++i) {
        uintptr_t record = item_record(begin, count, i), name = 0;
        if (!record)
            continue;
        out[i].present = true;
        if (swofty::mem::read(record + RECORD_NAME, name) && name)
            swofty::mem::c_string(name, out[i].name, 64);
    }
    return out;
}

inline std::string weekend_name(uintptr_t weekend)
{
    uintptr_t name = 0;
    std::string out;
    if (swofty::mem::read(weekend + offsetof(swofty::game::Weekend, name), name) && name)
        swofty::mem::c_string(name, out, 64);
    return out;
}

}
