#pragma once

#include "core/diagnostics/perf/memory_logic.hpp"
#include "core/diagnostics/perf_logic.hpp"

#include <vector>

// The memory the profiler's minute line reports (sysmem.cpp): system RAM and commit, the game's working set and
// private bytes, and each hardware adapter's VRAM through DXGI.
namespace perf::sysmem {

// Logs the RAM and every GPU adapter once, at the profiler's start.
void probe();
logic::MemoryMinute sample(double secs);

// The memory use lines, unless SWOFTY_PERF_MEMORY=0. `due` says why one is due this minute, or null; `log_holders` logs it
// from the processes the same minute read, and `watch` logs when a low memory warning would have appeared.
const char *due(const logic::MemoryMinute &m);
void log_holders(const char *why, const logic::MemoryMinute &m, const std::vector<memory::Process> &processes, double ms);
void watch(double now);

}
