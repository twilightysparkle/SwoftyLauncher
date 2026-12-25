#pragma once

// Car setups over the network, read in the widths of the game that wrote them (setup_wire_hooks.cpp).

namespace swofty_core::setup_wire_hooks {

// Finds the six game sites and places the hooks, all or none. SWOFTY_SETUP_WIRE=0 leaves them out.
void arm();
bool armed();

}
