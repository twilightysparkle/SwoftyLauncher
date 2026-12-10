#pragma once

#include "core/capacity/relocate_logic.hpp"

#include <cstddef>

namespace swofty_core::capacity::vehicle_system {

// The VehicleSystem plan (plans_vehicle_system.cpp).
extern const Plan plan;

// Its one extension, the vehicle table's slots 26 to VEHICLES - 1, as an index into plan.extensions.
inline constexpr size_t EXT_VEHICLES = 0;

}
