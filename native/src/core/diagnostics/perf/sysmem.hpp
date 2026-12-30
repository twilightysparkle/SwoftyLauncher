#pragma once

#include "core/diagnostics/perf/memory_logic.hpp"
#include "core/diagnostics/perf_logic.hpp"

#include <cstdint>
#include <vector>

// The memory the profiler's minute line reports (sysmem.cpp): system RAM and commit, the game's working set and
// private bytes, and each hardware adapter's VRAM through DXGI.
namespace perf::sysmem {

// Logs the RAM and every GPU adapter once, at the profiler's start.
void probe();
logic::MemoryMinute sample(double secs);

// The video memory of the busiest adapter at the last sample() that read one, and when. Takes no lock and calls nothing,
// for the load-stall report.
struct Video {
    uint64_t used = 0, budget = 0, at_ms = 0;
};
bool last_video(Video &out);

// The memory use lines, unless SWOFTY_PERF_MEMORY=0. `due` says why one is due this minute, or null; `log_holders` logs it
// from the processes the same minute read, and `watch` logs when a low memory warning would have appeared.
const char *due(const logic::MemoryMinute &m);
void log_holders(const char *why, const logic::MemoryMinute &m, const std::vector<memory::Process> &processes, double ms);
void watch(double now);

}
