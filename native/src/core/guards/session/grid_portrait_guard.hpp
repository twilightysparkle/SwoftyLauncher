#pragma once

#include <cstdint>

namespace runtime::grid_portraits {

// unavailable is why the session loader probe cannot run this, or nullptr.
void setup(const char *unavailable);

// From the probe at the first instruction of Sess_Loader_Update, on the game thread; load tells two loads apart.
void tick(uint64_t loader, uint64_t load);

// How many portraits the guard has released since the game started.
uint32_t released();

}
