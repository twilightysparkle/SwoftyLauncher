#include "core/capacity/plans_pit_crew.hpp"

// The pit crew scene plan (plans_pit_crew.hpp). The 36 ext_scaled rows come from re/db/relocations/pit_crew.tsv through
// relocations.py emit, with the instruction's offset and bytes on each known build: the cache's loads and stores in
// Game_PitStops_SetupCrew, Sess_PitStopUpdateJob_Update, Game_PitStops_CacheCarDiscLocators,
// Game_PitStops_UpdateCrewEquipmentTransforms and Car_Tyres_UpdateTyreVisibilityFromState (a callback SetupCrew makes,
// which holds its PitStopInstance at +0x30). No .data1 code reads the cache. The ready site zeroes the extension of each
// new PitStopInstance, as the inline construction zeroes the stock slots, so a slot reads "not looked up yet".
//
// SWOFTY_CAP_PIT_CREW=0 turns it off.

namespace swofty_core::capacity::pit {

namespace cap = swofty_core::capacity;

#include "core/capacity/plans_pit_crew.inc"

constexpr cap::Extension CREW_EXTENSIONS[] = {
    {.name = "car cache", .base = CREW_CACHE, .stride = 8, .cap = CREW_CACHE_SLOTS},
};

constexpr cap::Plan crew_plan{.name = "pit crew",
                              .env = "SWOFTY_CAP_PIT_CREW",
                              .owner = cap::Owner::heap("site_Game_PitStopInstance_AllocSize", CREW_SIZE),
                              .accessors = CREW_ACCESSORS,
                              .extensions = CREW_EXTENSIONS,
                              .ready = "site_Game_PitStopInstance_Allocated"};

}
