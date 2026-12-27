#pragma once

#include <cstddef>

namespace runtime {

// Writes the load-stall report's asset loader and memory section (asset_loader_logic.hpp) into out and returns its length, 0
// when it is off. Only the load-stall watchdog's report calls it, one report at a time.
size_t asset_loader_report(char *out, size_t cap);

}
