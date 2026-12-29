#include "core/boxes/era/coop_stop.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <string>

// Co-op list guard (re/bindings/session/site_Sess_GarageSlots_*.json).
//
// The save of a Co-op career names its entrant list by a number of the PC that saved it. On the other PC that number can
// be empty, and the session loads without a list. Sess_Assign_GarageSlotsByClass reads the list unchecked for the garage
// assignments 0 (the list's previous season standings) and 3 (its fixed garages): ACCESS_VIOLATION reading 0x48 at
// F1_25.exe+0x24ab144.
//
// At those two reads the guard closes the game with a line that says why, in every mode, only while there is no list: a
// room's session can be without it too, when the other player's game numbers its cars differently. It chooses no list
// and changes nothing. A list the room sends after the load began is there by then, so that
// load goes on. The instruction behind each site would fault in every case the guard stops, so it ends no session that
// could go on.
//
// Not covered: a third unchecked read of the list in the same function (0x1424aac1f on Steam 1.0.145), before the switch
// over the garage assignments. The game skips it for the class of manager the reported crashes had.
//
// SWOFTY_COOP_LIST_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;

constexpr const char *MIXIN = "swofty_core.dll (co-op list guard)";
constexpr const char *STANDINGS = "site_Sess_GarageSlots_ListStandings";
constexpr const char *ASSIGNMENTS = "site_Sess_GarageSlots_ListAssignments";
constexpr uintptr_t SELECTED_LIST = 0xe18;

constinit runtime::era::CoopLoad load;

void list_read(SwoftyContext *c)
{
    uintptr_t list = 0;
    if (!swofty::mem::read(static_cast<uintptr_t>(c->r15) + SELECTED_LIST, list))
        return;
    if (const char *why = load.stops(list))
        runtime::era_stop_session_load(why);
}

guards::SiteGuard guard{guards::CoreSetId::coop_list,
                        {
                            .set = MIXIN,
                            .name = "[era] co-op list guard",
                            .env = "SWOFTY_COOP_LIST_GUARD",
                            .needs = {STANDINGS, ASSIGNMENTS},
                            .mixins = {{STANDINGS, SWOFTY_MIXIN_SITE, 100, (void *)&list_read, nullptr},
                                       {ASSIGNMENTS, SWOFTY_MIXIN_SITE, 100, (void *)&list_read, nullptr}},
                            .armed = "a session whose list of cars is not on this PC stops with a message instead of "
                                     "faulting in the garage step",
                        }};

}

namespace runtime {

void coop_list_load(const std::string &game_mode) { load.begin(game_mode); }

}
