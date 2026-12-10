#pragma once

#include "core/capacity/capacity.hpp"

#include <array>
#include <bitset>
#include <cstdint>
#include <cstring>

// The terminal damage records of vehicles past the game's 27 (terminal_damage.cpp). No Windows or game code, so the
// host unit test includes it.
//
// The VehicleTerminalDamageSystem (0xfa0 bytes) keeps one 0x70-byte record per vehicle at +0x50, indexed by vehicle
// id, and their count, a qword, at +0xc20: room for 27. Car_TyreDamageMonitor_Update (KB 0x142f15ce0) rebuilds them
// when the vehicles are deserialised: it zeroes the count and appends a record for each vehicle id in turn with no
// capacity check, so a 28th record lands on the count and the fields after it, and the 36th runs past the block.
// Car_TerminalDamage_UpdateVehicle and every other reader check the id against the count first, so a vehicle with no
// record is one the game leaves alone.
//
// From the 28th on, the guard skips the game's append and keeps the record here instead, for AI cars only: human cars
// hold vehicle ids 0 to 26 (lanes/COMMON.md), and a human car past them, or a car the core cannot tell, gets no record.
namespace runtime::terminal_damage {

inline constexpr uintptr_t RECORDS = 0x50, RECORD = 0x70, COUNT = 0xc20, SYSTEM_SIZE = 0xfa0;
inline constexpr uint32_t GAME_RECORDS = (COUNT - RECORDS) / RECORD;
static_assert(GAME_RECORDS == 27);
inline constexpr uintptr_t RECORD_VEHICLE = 0x00, RECORD_COMPONENT = 0x08, RECORD_STATE = 0x68, RECORD_TIMER = 0x6c;
inline constexpr uint32_t VEHICLES = swofty_core::capacity::VEHICLES;

enum class Driver : uint8_t { ai, human, unknown };

enum class Append : uint8_t {
    // The game appends it: it still has room.
    game,
    // The core keeps it.
    core,
    // Nobody keeps it.
    refused,
};

constexpr Append append(uint64_t count, uint8_t vehicle, Driver driver, uint32_t held = GAME_RECORDS)
{
    if (count < held)
        return Append::game;
    if (vehicle >= VEHICLES || driver != Driver::ai)
        return Append::refused;
    return Append::core;
}

// With the capacity plan (capacity/plans_terminal_damage.cpp) the records past the 27th live in the system's extension,
// and its header holds the full count: the total after an append, given the game's count and the total before it. The
// game's own append makes the total its new count; the core's goes to extension slot `total` and adds one.
constexpr uint64_t total_after(Append a, uint64_t count, uint64_t total)
{
    return a == Append::game ? count + 1 : a == Append::core ? total + 1 : total;
}

// Whether Car_TerminalDamage_UpdateVehicle may post MessageVehicleTerminallyDamaged for a vehicle: its subscribers
// index tables of the game's 27 vehicles with no bound (the safety car logic graph handler stores at VehicleHelperSystem
// +0xa0 + id * 8), so a vehicle past them gets none until each subscriber holds VEHICLES.
constexpr bool posts_message(uint32_t vehicle) { return vehicle < GAME_RECORDS; }

using Record = std::array<uint8_t, RECORD>;

// A record as the game appends it: the vehicle id, its damage component, every part state and value 0, the state 0
// and the timer -1.
inline Record fresh(uint8_t vehicle, uint64_t component)
{
    Record r{};
    r[RECORD_VEHICLE] = vehicle;
    std::memcpy(&r[RECORD_COMPONENT], &component, sizeof component);
    const float none = -1.0f;
    std::memcpy(&r[RECORD_TIMER], &none, sizeof none);
    return r;
}

// The core's records: the vehicles past the game's 27 in the last rebuild of one system.
class Table {
public:
    void rebuild(uint64_t system)
    {
        system_ = system;
        held_.reset();
    }

    void put(uint64_t system, uint8_t vehicle, uint64_t component)
    {
        if (system != system_ || vehicle >= VEHICLES)
            return;
        records_[vehicle] = fresh(vehicle, component);
        held_.set(vehicle);
    }

    Record *find(uint64_t system, uint8_t vehicle)
    {
        return system && system == system_ && vehicle < VEHICLES && held_.test(vehicle) ? &records_[vehicle] : nullptr;
    }

    uint32_t held() const { return uint32_t(held_.count()); }

private:
    uint64_t system_ = 0;
    std::bitset<VEHICLES> held_;
    std::array<Record, VEHICLES> records_{};
};

// The ports for two `.data1` readers of the records (lanes/COMMON.md item 11, "Terminal damage ports"). Each body is
// wrapped on its `.xtls` thunk and runs for every car; past the records' capacity it reads no record (the game's count
// stops there), so the port then applies what the extension's record changes. Offsets are the KB build's, read from
// the bodies (re/bindings/ai/Ai_Handle_PitStateChanged_Thunk.json and
// re/bindings/game/Game_RepairTimes_QueueDamageRepairs_Thunk.json).
namespace ports {

// A record's front wing level and its four damage values.
inline constexpr uintptr_t RECORD_WING = 0x28, RECORD_DAMAGE = 0x58;
inline constexpr uint32_t DAMAGE_VALUES = 4;

// The pit object both bodies reach: the records' system at +0x2d8 and a pit status per car at +0x68 (0x10 bytes each,
// a pointer to the status first, its type at +0xc), read for cars 0 to 26 only.
inline constexpr uintptr_t PIT_RECORDS = 0x2d8, PIT_STATUS = 0x68, PIT_STATUS_STRIDE = 0x10, STATUS_TYPE = 0xc;
inline constexpr uint32_t PIT_STATUS_CARS = 27;

// Whether a front wing level wants the wing changed for a pit status type: 3 to 5 for type 0, 1 to 5 for type 1.
constexpr bool wing_wanted(uint32_t type, int32_t level)
{
    if (type == 0)
        return uint32_t(level - 3) <= 2;
    if (type == 1)
        return uint32_t(level - 1) < 5;
    return false;
}

// Ai_Handle_PitStateChanged (ai, msg): for a pit state message of kind 0xf or 2 and the AI's entry of the message's car
// (entries [ai+0x98, ai+0xa0), 0x28 bytes, the car in byte +0), byte entry+0x13 = wing_wanted(type, level) for cars 0 to
// 26, else 0. The pit object is [ai+0x68].
inline constexpr uintptr_t AI_PIT = 0x68, AI_ENTRIES = 0x98, AI_ENTRIES_END = 0xa0, AI_ENTRY = 0x28, AI_ENTRY_WING = 0x13;
inline constexpr uintptr_t MESSAGE_CAR = 0x10, MESSAGE_KIND = 0x18;
constexpr bool pit_state_kind(uint32_t kind) { return kind == 0xf || kind == 2; }

// Game_RepairTimes_QueueDamageRepairs (entry): the repairs a car's damage needs, each queued with
// Game_RepairTimes_AddRepair (entry, id), which skips an id already queued. Entry: tuning [entry] (a row of 12 bytes per
// id from +0x18, thresholds at +4..+0x10), system [entry+8] (VehicleSystem [+0x30], pit object [+0x38]), the car in
// byte +0x16, the queued {u32 id, float} items in [+0x20, +0x28).
inline constexpr uintptr_t ENTRY_SYSTEM = 0x08, ENTRY_CAR = 0x16, ENTRY_ITEMS = 0x20, ENTRY_ITEMS_END = 0x28, ENTRY_ITEM = 0x08;
inline constexpr uintptr_t SYSTEM_VEHICLES = 0x30, SYSTEM_PIT = 0x38;
inline constexpr uintptr_t VEHICLES_TABLE = 0xb0, VEHICLES_COUNT = 0x180, COMPONENT_CAR = 0x58;
inline constexpr uintptr_t CAR_PARTS = 0x580, PARTS_FIRST = 0x70, PART_STATES = 0x5d0, PART_INDEX = 0x2b0, STATE_SLOTS = 0xe8,
                           STATE_BROKEN = 0x38;
inline constexpr uint32_t PARTS = 4;
inline constexpr uintptr_t CAR_BLOCK = 0x570, BLOCK_FLAGS = 0x1988, BLOCK_WING = 0x199c;
inline constexpr uintptr_t TUNING_WING = 0x4, TUNING_FIRST = 0x8, TUNING_SECOND = 0xc, TUNING_THIRD = 0x10;

// The repair ids; FIRST is 0x11 xor a protected dword that holds 2 on the KB build.
inline constexpr uint32_t REPAIR_PARTS = 0x10, REPAIR_WING = 2, REPAIR_FIRST = 0x13, REPAIR_SECOND = 0x14, REPAIR_THIRD = 0x11,
                          REPAIR_FOURTH = 0x12;
inline constexpr uint32_t MAX_REPAIRS = 7;

struct Repair {
    // Any of the four parts with its state slot's broken byte set.
    bool parts_broken = false;
    // The car's block [car+0x570] and its flags and wing value.
    bool block = false;
    uint8_t flags = 0;
    float block_wing = 0.0f;
    // The car is 0 to 26, so the body reads its pit status type and wing level.
    bool status = false;
    uint32_t type = 0;
    int32_t level = 0;
    float damage[DAMAGE_VALUES] = {};
    float tuning_wing = 0.0f, first = 0.0f, second = 0.0f, third = 0.0f;
};

struct Repairs {
    uint32_t n = 0;
    uint32_t id[MAX_REPAIRS] = {};
    void add(uint32_t v)
    {
        if (n < MAX_REPAIRS)
            id[n++] = v;
    }
};

// Every id the body queues, in its order, for a car the VehicleSystem holds. A float compare that meets a NaN queues
// nothing, as the body's ucomiss and jb/jae do.
constexpr Repairs repairs(const Repair &r)
{
    Repairs out;
    if (r.parts_broken)
        out.add(REPAIR_PARTS);
    if (r.block) {
        if (r.flags & 2)
            out.add((r.flags & 1) == 0 ? 1u : 0u);
        if (r.block_wing >= r.tuning_wing || (r.status && wing_wanted(r.type, r.level)))
            out.add(REPAIR_WING);
    }
    if (r.damage[0] >= r.first)
        out.add(REPAIR_FIRST);
    if (r.damage[1] >= r.second)
        out.add(REPAIR_SECOND);
    if (r.damage[2] >= r.third)
        out.add(REPAIR_THIRD);
    if (r.damage[3] >= r.third)
        out.add(REPAIR_FOURTH);
    return out;
}

// The ids the record decides, in the body's order: what a car past the records' capacity is missing after the body
// ran with no record (wing level 0 and damage 0), queued after it (AddRepair skips the ones it already has).
constexpr Repairs record_repairs(const Repair &r)
{
    Repairs out;
    if (r.block && !(r.block_wing >= r.tuning_wing) && r.status && wing_wanted(r.type, r.level))
        out.add(REPAIR_WING);
    if (r.damage[0] >= r.first)
        out.add(REPAIR_FIRST);
    if (r.damage[1] >= r.second)
        out.add(REPAIR_SECOND);
    if (r.damage[2] >= r.third)
        out.add(REPAIR_THIRD);
    if (r.damage[3] >= r.third)
        out.add(REPAIR_FOURTH);
    return out;
}

// The ids a queue gains from a body run: `want` without those already queued or repeated, in order.
constexpr Repairs gained(const Repairs &want, const uint32_t *before, uint32_t before_n)
{
    Repairs out;
    for (uint32_t i = 0; i < want.n; i++) {
        bool had = false;
        for (uint32_t k = 0; k < before_n && !had; k++)
            had = before[k] == want.id[i];
        for (uint32_t k = 0; k < out.n && !had; k++)
            had = out.id[k] == want.id[i];
        if (!had)
            out.add(want.id[i]);
    }
    return out;
}

}

}
