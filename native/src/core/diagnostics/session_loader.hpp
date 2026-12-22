#pragma once

#include <cstddef>
#include <cstdint>

namespace runtime {

// Writes the load-stall report's session loader section (session_loader_logic.hpp) into out, naming code addresses
// with name, and returns its length. Only the load-stall watchdog's report calls it, one report at a time.
size_t session_loader_report(char *out, size_t cap, void (*name)(char *out, size_t cap, uint64_t at));

// Writes the report's top line: what the session load in flight waits for, or that it is unknown. Writes nothing and
// returns 0 when StateLoadSession is not entering or updating.
size_t session_load_summary(char *out, size_t cap);

}
