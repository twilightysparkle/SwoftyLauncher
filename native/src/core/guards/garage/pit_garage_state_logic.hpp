#pragma once

#include <cstdint>
#include <cstdio>
#include <string>

namespace runtime::pit_garage_state {

// The pit lane system's per-garage state words (PitLaneSystem +0x210, u32 0, 1 or 2) are indexed by the slot the game
// takes from a car's pit lane box (+0xe0): box >> 1, 12 for the box 99. The game's own slots end at 13, the one
// Game_PitLane_PutVehicleInPitBox gives a car past index 26.
constexpr uint32_t SLOTS = 14;
constexpr uint32_t SPECIAL_BOX = 99, SPECIAL_SLOT = 12;

constexpr uint32_t slot_of(uint32_t box) { return box == SPECIAL_BOX ? SPECIAL_SLOT : box >> 1; }

constexpr bool slot_usable(uint64_t slot, uint32_t words = SLOTS) { return slot < words; }

// The store's pattern once the pit lane plans have rewritten it: the garage state displacement (stock 10 02 00 00) as
// the system plan placed it and, with the manager plan, the safety car's slot (mov eax, 0xc: B8 0C 00 00 00) as that
// plan raised it (0 keeps the stock slot). Every other byte stays, so a build whose stores differ still finds none.
inline std::string relocated_pattern(const std::string &stock, uint32_t garage_disp, uint32_t safety_car_slot)
{
    auto hex = [](uint32_t v) {
        char b[16];
        std::snprintf(b, sizeof b, "%02X %02X %02X %02X", v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, v >> 24);
        return std::string(b);
    };
    std::string out = stock;
    auto swap = [&out](const std::string &from, const std::string &to) {
        for (size_t at = out.find(from); at != std::string::npos; at = out.find(from, at + to.size()))
            out.replace(at, from.size(), to);
    };
    swap("10 02 00 00", hex(garage_disp));
    if (safety_car_slot)
        swap("B8 0C 00 00 00", "B8 " + hex(safety_car_slot));
    return out;
}

}
