#pragma once

#include "core/capacity/capacity.hpp"
#include "core/capacity/extension_logic.hpp"

#include <cstddef>
#include <cstdint>

// The VehicleSystem's vehicle table and the ControllerSystem fields its per-car body reads, with no Windows calls, so
// the host unit test runs them (plans_vehicle_system.cpp holds the plan and the hooks).
namespace swofty_core::capacity::vehicle_system {

// The owner: 0x290 bytes, one slot per vehicle id at +0xb0 (a pointer, null for an entity with no vehicle component),
// room for 26, and the count right after the last slot.
inline constexpr uint32_t SYSTEM_SIZE = 0x290;
inline constexpr uint32_t TABLE = 0xb0;
inline constexpr uint32_t SLOT = 8;
inline constexpr uint32_t GAME_SLOTS = 26;
inline constexpr uint32_t COUNT = 0x180;
static_assert(TABLE + GAME_SLOTS * SLOT == COUNT);

// The plan's one extension: the slots of ids 26 to VEHICLES - 1, with the full count in its header.
inline constexpr Extension EXTENSION{.name = "vehicles", .base = TABLE, .stride = SLOT, .cap = GAME_SLOTS, .count = COUNT};

// A slot's component points to its car at +0x58. The list builder's own loop after the append and vtable slot 25 read
// the slot and that pointer for every id below the count with no null check, so no slot below the total may be empty.
inline constexpr uint32_t SLOT_CAR = 0x58;
// The car's FuelECU system (CarFuelEcu), which Sess_Get_CarScaledTrackOrPracticeMetric reads for every car whose slot
// and car are set with no null check of its own (0x1436ae6ee).
inline constexpr uint32_t CAR_FUEL_ECU = 0x548;

// The count the game keeps for the readers no row patches: the slots it holds, never past its 26.
constexpr uint64_t game_count(uint64_t total) { return total < GAME_SLOTS ? total : GAME_SLOTS; }

// The ControllerSystem fields its per-car body reads on every known build: the entity vector's begin and end, and the
// VehicleSystem. Nothing else of the ControllerSystem is read on any path.
inline constexpr uint32_t CONTROLLER_ENTITIES = 0x30;
inline constexpr uint32_t CONTROLLER_ENTITIES_END = 0x38;
inline constexpr uint32_t CONTROLLER_VEHICLES = 0x90;

// The input result fields the body writes on the object each of the entity's two input components (+0x20, +0x28)
// returns from its vtable slot 3.
inline constexpr uint32_t COMPONENTS[] = {0x20, 0x28};
inline constexpr uint32_t COMPONENT_RESULT_SLOT = 0x18;
inline constexpr uint32_t RESULTS[] = {0x0c, 0x14, 0x18};

// A stand-in ControllerSystem for one call of the body: the real entity vector and a view of the VehicleSystem.
struct Controller {
    uint64_t words[(CONTROLLER_VEHICLES + 8) / 8] = {};
};

// A stand-in VehicleSystem that shows the body car `id` alone: its count and its slot at the stock offsets, so every
// id up to VEHICLES - 1 fits.
struct View {
    uint64_t words[(TABLE + VEHICLES * SLOT) / 8] = {};
};
static_assert(sizeof(View) > COUNT);

// Fills the view for car `id` of a table that holds `total` cars, `slot` being its slot's value: the body runs the car
// when id < total and its slot is set, and skips it otherwise, as the game skips an id at or past its count. Slot 26
// lies on the count, so for id 26 the slot itself is the count: the body compares the count with the id unsigned, and
// a pointer is far above 26. False for an id the view cannot hold.
constexpr bool fill_view(View &v, uint32_t id, uint64_t total, uint64_t slot)
{
    if (id >= VEHICLES)
        return false;
    for (uint64_t &w : v.words)
        w = 0;
    if (id >= total || !slot)
        return true;
    uint32_t at = TABLE + id * SLOT;
    v.words[COUNT / 8] = at == COUNT ? slot : uint64_t(id) + 1;
    v.words[at / 8] = slot;
    return true;
}

// What the body reads of the view for `id`: the count it compares the id with and the slot it takes when the count is
// above the id (0 when it skips the car).
constexpr uint64_t view_slot(const View &v, uint32_t id)
{
    if (id >= VEHICLES || v.words[COUNT / 8] <= id)
        return 0;
    return v.words[(TABLE + id * SLOT) / 8];
}

}
