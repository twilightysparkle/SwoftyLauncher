#pragma once

#include <cstdint>

namespace hud::slots {

// The HUD customisation data, found from the flow thread that calls this; 0 until the game has made it.
uintptr_t flow_data();

}
