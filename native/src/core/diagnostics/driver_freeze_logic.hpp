#pragma once

#include <atomic>
#include <cstdint>

// What shows that a freeze is the graphics driver's, for the frozen notice (frozen_notice.cpp).
//
// NvCamera64.dll runs NVIDIA's game filters and photo mode inside Present. Three players' freezes had the render thread
// stopped in a wait under it, holding a lock another thread of the game waited for. The DLL is loaded in many healthy
// games, so only a stack of the thread that is stopped in Present counts.
//
// A graphics driver's fault is passed on and often survived, so it says nothing by itself. One game went on for minutes
// after it, a frame every 1.45 s, and never presented again (frozen_notice_logic.hpp).

namespace runtime::driver_freeze {

constexpr const char *kCamera = "NvCamera64.dll";
// A Present takes milliseconds; one this old when a freeze is reported (6 s without a frame) is stopped.
constexpr uint64_t kStuckPresentMs = 3000;

// Graphics drivers' user-mode DLLs, by the start of their name; the launcher's list (known_problems/graphics.rs).
constexpr const char *kDrivers[] = {"nvwgf2um", "nvd3dum",  "nvoglv",    "nvlddmkm", "amdxc64", "amdxx64",
                                    "atidxx64", "igd12umd", "igd10iumd", "igdumdim", "igc64"};

inline char lower(char c) { return c >= 'A' && c <= 'Z' ? char(c - 'A' + 'a') : c; }

inline bool starts(const char *text, const char *prefix)
{
    for (; *prefix; text++, prefix++)
        if (lower(*text) != lower(*prefix))
            return false;
    return true;
}

// `at` is a module and offset, as nvwgf2umx.dll+0x47c1b3.
inline bool driver_module(const char *at)
{
    for (const char *driver : kDrivers)
        if (at && starts(at, driver))
            return true;
    return false;
}

// `modules` are the module names of a thread's frames, null where a frame has none.
inline bool camera_stuck(const char *const *modules, int n, uint64_t in_present_ms)
{
    if (in_present_ms < kStuckPresentMs)
        return false;
    for (int i = 0; i < n; i++)
        if (modules[i] && starts(modules[i], kCamera))
            return true;
    return false;
}

struct Signs {
    std::atomic<uint64_t> camera_at{0}, fault_at{0};
    std::atomic<uintptr_t> fault_ip{0};

    // `at` names the address the first time it faults and is null after that.
    void fault(uintptr_t ip, const char *at, uint64_t now)
    {
        if (at) {
            if (!driver_module(at))
                return;
            fault_ip.store(ip);
        } else if (!ip || ip != fault_ip.load()) {
            return;
        }
        fault_at.store(now);
    }
};

inline constinit Signs signs;

}
