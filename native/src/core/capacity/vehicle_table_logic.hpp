#pragma once

#include "core/capacity/relocate_logic.hpp"

#include <cstdint>

// The vehicle table plan (re/db/relocations/vehicle_table.tsv, lanes/vtable.md in the GT3 repo). The game keeps its cars
// in g_Sess_VehicleTable, 32 CarLive pointers indexed by vehicle id, with their count in the byte g_Sess_VehicleCount
// four bytes below it. The plan moves both into one core block of VEHICLES slots and patches every rip-relative
// instruction of the code section toward them (155 toward the count, 170 toward the table, on all four builds the
// core knows), found by scan. The game's own 32 slots and count stay for the .data1 code that reads them (56
// instructions toward each, never patched): the core writes them as a mirror of the block's first 32 slots, with the
// count clamped to 32, at the only two places the game writes the table (the adder and the remover). This header holds
// the plan's data and the mirror's rules, with no Windows calls, for the host unit test.
namespace swofty_core::capacity::vehicle_table {

using runtime::build_proof::Build;

// The game's slots, which .data1 code indexes.
inline constexpr uint32_t GAME_SLOTS = 32;
// Offsets from g_Sess_VehicleCount, the plan's owner.
inline constexpr uint32_t COUNT_AT = 0;
inline constexpr uint32_t TABLE_AT = 4;

inline constexpr Move MOVES[] = {
    {.from = COUNT_AT, .to = COUNT_AT + 1, .size = 1},
    {.from = TABLE_AT, .to = TABLE_AT + GAME_SLOTS * 8, .size = VEHICLES * 8},
};

inline constexpr ScanCount COUNT_REFS[] = {
    {Build::kb, 155},
    {Build::steam_1_0_145, 155},
    {Build::ea, 155},
    {Build::ea_1_0_145, 155},
};
inline constexpr ScanCount TABLE_REFS[] = {
    {Build::kb, 170},
    {Build::steam_1_0_145, 170},
    {Build::ea, 170},
    {Build::ea_1_0_145, 170},
};
inline constexpr Scan SCANS[] = {
    {.offset = COUNT_AT, .counts = COUNT_REFS},
    {.offset = TABLE_AT, .counts = TABLE_REFS},
};

inline constexpr uint32_t clamp(uint32_t count) { return count < GAME_SLOTS ? count : GAME_SLOTS; }

// What the game's slots and count must hold for a block: its first 32 slots and its count clamped to 32.
struct Mirror {
    uint64_t *slots = nullptr;
    uint8_t *count = nullptr;
};

struct Block {
    const uint64_t *slots = nullptr;
    const uint8_t *count = nullptr;
};

// The first slot (or GAME_SLOTS for the count) where the mirror differs from the block, -1 when it matches; slot `skip`
// is not compared (the remover has already written it).
inline int mismatch(const Mirror &m, const Block &b, int skip = -1)
{
    if (*m.count != clamp(*b.count))
        return int(GAME_SLOTS);
    for (uint32_t j = 0; j < GAME_SLOTS; j++)
        if (int(j) != skip && m.slots[j] != b.slots[j])
            return int(j);
    return -1;
}

// The adder is about to store `car` at slot `id` of the block and make the count id + 1.
inline void on_add(const Mirror &m, uint32_t id, uint64_t car)
{
    if (id < GAME_SLOTS)
        m.slots[id] = car;
    *m.count = uint8_t(clamp(id + 1));
}

// The remover has moved the last car into the freed slot of the block and is about to make the count `count` and clear
// slot `count`: the mirror takes the block's slots below the new count and clears the rest.
inline void on_remove(const Mirror &m, const Block &b, uint32_t count)
{
    for (uint32_t j = 0; j < GAME_SLOTS; j++)
        m.slots[j] = j < count ? b.slots[j] : 0;
    *m.count = uint8_t(clamp(count));
}

}
