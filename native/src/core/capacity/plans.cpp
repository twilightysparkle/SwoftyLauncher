#include "core/capacity/plans_pit_crew.hpp"
#include "core/capacity/plans_terminal_damage.hpp"
#include "core/capacity/plans_vehicle_system.hpp"
#include "core/capacity/relocate.hpp"
#include "core/capacity/vehicle_table.hpp"

namespace swofty_core::capacity {

namespace {

// The pit system and manager plans (plans_pit.cpp) are not listed: code outside the pit lane reads the car state and
// vehicle record pairs they move, so they wait for an in-place growth of those pairs.
constexpr const Plan *PLANS[] = {&vehicle_table_plan, &terminal_damage::plan, &pit::crew_plan, &vehicle_system::plan};

}

std::span<const Plan *const> plans() { return PLANS; }

}
