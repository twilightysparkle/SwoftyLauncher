#pragma once

#include "core/capacity/relocate_logic.hpp"

#include <cstdint>

// The pit lane's capacity plans (plans_pit.cpp; lanes/pit.md "Raise design" in the GT3 repo). The PitLaneSystem (0x320
// bytes, made by Game_GameConfig_AddAllSystems) keeps 27 {allocator, car state} pairs at +0x60 and one garage state word
// per team garage at +0x210; its PitLaneMovementManager (0xca0 bytes, made in Game_PitLane_Ctor, kept at system +0x48)
// keeps 13 box records of 0x90 bytes at +0x40, 13 box handles at +0x790, a spline cache of 24 seats at +0x7f8 and 27
// {allocator, vehicle record} pairs at +0x930. Both plans move those arrays past the owner's old end at their full
// size: VEHICLES pairs, BOXES boxes and garage states (the team boxes and the safety car's at SAFETY_CAR_BOX), two
// seats per box. The old places stay allocated: the pair arrays keep a mirror of the stock vehicles for the .data1
// code that still reads them there (pit_lane.cpp).
namespace swofty_core::capacity::pit {

inline constexpr uint32_t STOCK_VEHICLES = 27;
inline constexpr uint32_t BOXES = VEHICLES / 2 + 1;
inline constexpr uint32_t SAFETY_CAR_BOX = VEHICLES / 2;
inline constexpr uint32_t SEATS = 2 * BOXES;

inline constexpr uint32_t SYSTEM_SIZE = 0x320;
inline constexpr uint32_t SYSTEM_PAIRS_OLD = 0x60;
inline constexpr uint32_t SYSTEM_GARAGE_OLD = 0x210;
inline constexpr uint32_t SYSTEM_GARAGE_END_OLD = 0x248;

inline constexpr uint32_t MANAGER_SIZE = 0xca0;
inline constexpr uint32_t MANAGER_BOXES_OLD = 0x40;
inline constexpr uint32_t MANAGER_HANDLES_OLD = 0x790;
inline constexpr uint32_t MANAGER_SPLINES_OLD = 0x7f8;
inline constexpr uint32_t MANAGER_SPLINES_END_OLD = 0x8b8;
inline constexpr uint32_t MANAGER_PAIRS_OLD = 0x930;
inline constexpr uint32_t MANAGER_PAIRS_END_OLD = 0xae0;
inline constexpr uint32_t MANAGER_SYSTEM = 0xae8;
inline constexpr uint32_t BOX_RECORD = 0x90;
inline constexpr uint32_t PAIR = 0x10;

// Where layout() puts each move: past the owner's 16-aligned end, in order, each keeping its offset mod 16.
constexpr uint32_t place(uint32_t cursor, uint32_t from) { return cursor + ((from - cursor) & 15); }

inline constexpr uint32_t SYS_PAIRS = place(SYSTEM_SIZE, SYSTEM_PAIRS_OLD);
inline constexpr uint32_t SYS_GARAGE = place(SYS_PAIRS + VEHICLES * PAIR, SYSTEM_GARAGE_OLD);
inline constexpr uint32_t MGR_BOXES = place(MANAGER_SIZE, MANAGER_BOXES_OLD);
inline constexpr uint32_t MGR_HANDLES = place(MGR_BOXES + BOXES * BOX_RECORD, MANAGER_HANDLES_OLD);
inline constexpr uint32_t MGR_SPLINES = place(MGR_HANDLES + BOXES * 8, MANAGER_SPLINES_OLD);
inline constexpr uint32_t MGR_PAIRS = place(MGR_SPLINES + SEATS * 8, MANAGER_PAIRS_OLD);

static_assert(SYS_PAIRS == 0x320 && SYS_GARAGE == 0x720, "the system layout the accessor rows were checked against");
static_assert(MGR_BOXES == 0xca0 && MGR_HANDLES == 0x1f30 && MGR_SPLINES == 0x2038 && MGR_PAIRS == 0x2250,
              "the manager layout the accessor rows were checked against");

extern const Plan system_plan;
extern const Plan manager_plan;

}
