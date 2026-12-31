#pragma once

#include "core/diagnostics/session_freeze_logic.hpp"

// Tells the player that the game has frozen (frozen_notice_logic.hpp): a line over the game, and
// swofty\frozen.json, which the launcher and its room software read. Called on the load-stall watchdog's thread.

namespace runtime::frozen_notice {

void setup();
void poll(const session_freeze::Look &l, bool race, bool loading);
void busy();

}
