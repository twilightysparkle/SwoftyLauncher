#pragma once

#include "core/hud/slots_logic.hpp"

#include <cstdint>
#include <map>
#include <string>

namespace hud::slots {

// The default each slot key was last read with, which is what a session picks its placement by; a slot no addon has
// read is not in it.
std::map<std::string, Default> read_defaults();

// The HUD customisation data, found from the flow thread that calls this; 0 until the game has made it.
uintptr_t flow_data();

}
