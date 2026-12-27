#pragma once

#include <cstddef>
#include <cstdint>

namespace runtime {

// Writes the load-stall report's front end boot route section (boot_route_logic.hpp) into out, naming code addresses
// with name, and returns its length. Only the load-stall watchdog's report calls it, one report at a time.
size_t boot_route_report(char *out, size_t cap, void (*name)(char *out, size_t cap, uint64_t at));

// A flow state changed (career.cpp): keeps the StateFTUE node, for the report only, while that state runs, and writes one
// line when it is left: how long it waited and what flow_boot has of ours.
void boot_route_flow(uint32_t hash, uint32_t to, uint64_t node);

// StateFTUE runs and still waits on its load job.
bool boot_job_running();

}
