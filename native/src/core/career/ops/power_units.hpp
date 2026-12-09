#pragma once

#include <cstddef>

namespace career::ops::live {

struct PowerUnits {
    bool found = false;
    size_t moved = 0, missing = 0;
};

PowerUnits follow_power_units(const char *why);
void repair_power_units_on_hub();

}
