#pragma once

#include "core/career/career_state.hpp"

#include <cstdint>
#include <string>
#include <vector>

// What the career library's flow states and API (career.cpp) and its reads of the championship entity
// (career_entity.cpp) share.
namespace career::game {

// The binding's address, resolved once (a miss before code ready is resolved again on the next call).
uintptr_t binding(const std::string &id);

// The championship entity, or 0 while none is loaded or its chain does not read.
uintptr_t entity();
// The entity's component of a k_Career_<type>Desc (or a full k_ desc id), or 0.
uintptr_t component(uintptr_t e, const char *type);
// The entity's component of that desc, or 0.
uintptr_t component_by_desc(uintptr_t e, uintptr_t desc);
// The loaded career's components, mode and human entrant.
career::state::Components poll();
// The look handle of the human entrant's driver (EntrantRecord.driver_customisation) in `out`; false while no
// career is loaded, any read of its entrants fails, not exactly one of them is human or SWOFTY_CAREER_LOOK=0. It only
// reads guarded memory and never calls the game.
bool player_look(uint32_t &out);
// The driver keys (EntrantRecord.id_lo) of the career's human entrants, two in a career with two human drivers. Empty
// while no career is loaded or any read of its entrants fails. It only reads guarded memory and never calls the game.
std::vector<uint32_t> human_drivers();
// Hands the entity's entrants to the My Team vehicle heal.
void heal_my_team();

}
