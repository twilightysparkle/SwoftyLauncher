#include "core/capacity/plans_pit.hpp"

// The pit lane's two relocation plans (plans_pit.hpp). Every accessor is function-scoped (lanes/COMMON.md "Shared
// mechanisms" item 7): the rows come from re/db/relocations/pit_system.tsv and pit_manager.tsv through relocations.py
// emit, with the instruction's offset and bytes on each known build. The system plan moves the car state pairs and the
// garage states; the manager plan, which needs the system plan, moves the box records, box handles, spline cache and
// vehicle record pairs, and raises the vehicle bounds (26 and 27 to VEHICLES - 1 and VEHICLES), the safety car's box
// (12 to SAFETY_CAR_BOX) and the box count (13 to BOXES). The replay recordable stream pair (Serialize and
// Deserialize) runs on the system's base at +0x20, so its garage state rows read this+0x1f0 for sys+0x210 and take
// SYS_GARAGE - 0x20; the stream keeps its stock 13 words.
//
// SWOFTY_CAP_PIT_SYSTEM=0 and SWOFTY_CAP_PIT_MANAGER=0 turn them off; the manager plan is refused without the system
// plan.

namespace swofty_core::capacity::pit {

namespace cap = swofty_core::capacity;

#include "core/capacity/plans_pit_system.inc"

#include "core/capacity/plans_pit_manager.inc"

// The garage states keep one word past the last box, as the stock 0x38 bytes hold 14 words for 13 boxes.
constexpr cap::Move SYSTEM_MOVES[] = {
    {.from = SYSTEM_PAIRS_OLD, .to = SYSTEM_GARAGE_OLD, .size = VEHICLES * PAIR},
    {.from = SYSTEM_GARAGE_OLD, .to = SYSTEM_GARAGE_END_OLD, .size = (BOXES + 1) * 4},
};

constexpr cap::Move MANAGER_MOVES[] = {
    {.from = MANAGER_BOXES_OLD, .to = MANAGER_HANDLES_OLD, .size = BOXES * BOX_RECORD},
    {.from = MANAGER_HANDLES_OLD, .to = MANAGER_SPLINES_OLD, .size = BOXES * 8},
    {.from = MANAGER_SPLINES_OLD, .to = MANAGER_SPLINES_END_OLD, .size = SEATS * 8},
    {.from = MANAGER_PAIRS_OLD, .to = MANAGER_PAIRS_END_OLD, .size = VEHICLES * PAIR},
};

constexpr cap::Plan system_plan{.name = "pit system",
                                .env = "SWOFTY_CAP_PIT_SYSTEM",
                                .owner = cap::Owner::heap("site_Game_PitLane_SystemAllocSize", SYSTEM_SIZE),
                                .moves = SYSTEM_MOVES,
                                .accessors = SYSTEM_ACCESSORS};

constexpr cap::Plan manager_plan{.name = "pit manager",
                                 .env = "SWOFTY_CAP_PIT_MANAGER",
                                 .owner = cap::Owner::heap("site_Game_PitLane_ManagerAllocSize", MANAGER_SIZE),
                                 .moves = MANAGER_MOVES,
                                 .accessors = MANAGER_ACCESSORS,
                                 .after = "pit system"};

}
