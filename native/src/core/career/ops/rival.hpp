#pragma once

namespace career::ops::live {

// Checks each human's teammate rival against the line-up and, with
// SWOFTY_TEAMMATE_RIVAL_REFRESH=1, has the game rebuild the rivalries when one
// is out of date (rival_logic.hpp). Asked for on any thread, run by
// run_teammate_check from the flow tick.
void request_teammate_check(const char *moment);
void teammate_check_career_loaded();
void run_teammate_check();

} // namespace career::ops::live
