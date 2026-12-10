#pragma once

#include "core/capacity/relocate_logic.hpp"

#include <cstdint>

// The pit crew scene plan (plans_pit_crew.cpp; lanes/pit.md in the GT3 repo). Game_PitstopSystem_VSlot8 makes one
// PitStopInstance (0x660 bytes, vtable 0x14561c8f8) per world pit slot, 32 of them. Each keeps a lazy per-car pointer
// cache of 32 slots at +0x458, indexed by vehicle id and bounded only by the vehicle list's count, so an id of 32 or
// more reads and writes the records after it (a 40-car session dies at id 37 while the session loads). The plan makes
// the cache an extension table (lanes/COMMON.md item 11): ids 32 to VEHICLES - 1 live past the old end, and every
// load and store of a slot is an ext_scaled site.
namespace swofty_core::capacity::pit {

inline constexpr uint32_t CREW_SIZE = 0x660;
inline constexpr uint32_t CREW_CACHE = 0x458;
inline constexpr uint32_t CREW_CACHE_SLOTS = 32;

extern const Plan crew_plan;

}
