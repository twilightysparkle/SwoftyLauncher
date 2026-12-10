#pragma once

#include "core/capacity/relocate_logic.hpp"

#include <cstdint>

namespace swofty_core::capacity {

// The vehicle table plan (vehicle_table_logic.hpp).
extern const Plan vehicle_table_plan;

struct VehicleTable {
    // CarLive pointers by vehicle id.
    uint64_t table = 0;
    // The byte that counts them.
    uint64_t count = 0;
};

// Where the core reads the game's cars: the plan's block once it applied (every car, up to VEHICLES), else the game's
// g_Sess_VehicleTable and g_Sess_VehicleCount (up to 32). Both zero when the bindings do not resolve.
VehicleTable live_vehicle_table();

}
