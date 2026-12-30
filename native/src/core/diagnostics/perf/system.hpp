#pragma once

#include "core/diagnostics/perf/memory_logic.hpp"
#include "core/diagnostics/perf/pacing_logic.hpp"

#include <string>
#include <vector>

// The machine around the game for the profiler (perf.cpp): the displays and the game's window and swapchain, each GPU's
// WDDM version, scheduling, clocks, sensors and 3D engine use, the CPU's load and clocks, the Windows settings that change
// frame pacing, and the other processes and overlay modules. Nothing here needs admin rights or a library the game does
// not ship with Windows; every call but learn_chain runs on the profiler's writer thread.

namespace perf::sys {

struct Minute {
    pace::GpuMinute gpu;
    unsigned gpu_index = 0;
    pace::SysCpuMinute cpu;
    double refresh = 0;
    std::string display;
    double other_cores = -1;
    std::vector<pace::Hog> hogs;
    std::vector<std::string> tools, modules;
    std::vector<memory::Process> processes;
    // The launcher's own processes, read every minute.
    std::vector<memory::Group> launched;
    double memory_ms = 0;
};

void boot();
void learn_chain(void *swapchain);
void sample();
// `with_memory` also reads how much memory every other process holds.
Minute minute(double secs, bool with_memory);
bool session(pace::GpuMinute &gpu, unsigned &gpu_index, pace::SysCpuMinute &cpu, std::string &display);

}
